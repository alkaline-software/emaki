//! An equation written in where it stands in a box of words: the engine's
//! own page of one line, with Word's commands and its cards of structures,
//! symbols and ready-made equations. The host draws it over the box, at the
//! box's zoom, and has it back when it is done.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::ActiveTheme as _;
use serde_json::{json, Value};
use wordcraft_doc::math::Arg;
use wordcraft_doc::props::Align;
use wordcraft_doc::{Document, InlineObject, Pos};
use wordcraft_engine::math_gallery::{BUILT_INS, STRUCTURES, SYMBOL_SETS};
use wordcraft_engine::{MathEdit, Selection, Session};

use super::{shot, Equation};
use crate::ambient::Blink;
use crate::i18n::{phrase, t};
use crate::menu::Entry;
use crate::office_ui::{Card, Cell as PickCell, Cells, Face, Picked, Picker};
use crate::parts::draw;
use crate::ribbon::{call, does, menu, named, row, row_on, set, Hue, Ribbon, Set};

actions!(equation, [NextPlace, LastPlace, Leave]);

const CONTEXT: &str = "PartEquation";

/// Tab and Escape are the window's own, and a key that is bound reaches no listener: they are bound here too.
pub fn key_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("tab", NextPlace, Some(CONTEXT)), KeyBinding::new("shift-tab", LastPlace, Some(CONTEXT)), KeyBinding::new("escape", Leave, Some(CONTEXT))]
}

pub enum EquationEvent {
    /// It is not what it was: the box may have another size.
    Changed,
    /// Done with, by Escape, by the tool or by a press elsewhere.
    Done(Equation),
}

/// What of an equation its tools show. The host keeps it (`EquationView::now`), since a page of tools is made with no window at hand.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Now {
    pub latex: bool,
    pub plain: bool,
    pub display: bool,
}

/// What is composed stands in the equation until it is settled: what there was before it.
struct Before {
    doc: Document,
    math: Option<MathEdit>,
    marked: usize,
}

/// A structure drawn small, in the ink it was drawn in.
type Small = HashMap<(String, u32), Option<Arc<RenderImage>>>;

pub struct EquationView {
    session: Session,
    focus: FocusHandle,
    picker: Entity<Picker>,
    now: Rc<Cell<Now>>,
    size: f32,
    color: Option<u32>,
    /// The words' ink where the box stands, for an equation with none of its own.
    ink: u32,
    zoom: f32,
    /// How wide the box is, in points.
    wide: f32,
    out: bool,
    before: Option<Before>,
    small: Small,
    /// What was last drawn: of which state, at which scale, and the picture.
    drawn: Option<((u64, u32, u32), Arc<RenderImage>, (f32, f32), f32)>,
    blink: Blink,
    _picked: Subscription,
}

impl EventEmitter<EquationEvent> for EquationView {}

/// The equation is the first thing of the first line.
fn at() -> Pos {
    Pos::body(0, 0)
}

impl EquationView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let picker = cx.new(|cx| Picker::new(window, cx));
        cx.observe(&picker, |_, _, cx| cx.notify()).detach();
        let _picked = cx.subscribe(&picker, |this, _, e: &Picked, cx| {
            let (cmd, with) = match e.what {
                "part-eq-symbol" => ("equation.insertSymbol", json!({ "char": e.key })),
                "part-eq-ready" => ("equation.insertStructure", json!({ "linear": e.key })),
                _ => ("equation.insertStructure", json!({ "id": e.key })),
            };
            this.run(cmd, &with, cx);
        });
        EquationView {
            session: Session::new(Equation::default().document(1000., Align::Left)),
            focus: cx.focus_handle(),
            picker,
            now: Default::default(),
            size: 18.,
            color: None,
            ink: 0,
            zoom: 1.,
            wide: 1000.,
            out: false,
            before: None,
            small: HashMap::new(),
            drawn: None,
            blink: Default::default(),
            _picked,
        }
    }

    pub fn now(&self) -> Rc<Cell<Now>> {
        self.now.clone()
    }

    /// Whether one is being written.
    pub fn is_out(&self) -> bool {
        self.out
    }

    /// Takes an equation to be written in: `wide` is its box's width in
    /// points less its edges, and `ink` the box's words' (`RRGGBB`).
    pub fn open(&mut self, equation: &Equation, wide: f32, ink: u32, window: &mut Window, cx: &mut Context<Self>) {
        let latex = self.session.math_latex;
        self.session = Session::new(equation.document(wide, Align::Left));
        self.session.math_latex = latex;
        (self.size, self.color, self.ink, self.wide, self.out, self.before, self.drawn) = (equation.size, equation.color, ink, wide, true, None, None);
        self.session.sel = Selection::caret(at());
        // At its end, or in its first empty place.
        let end = wordcraft_doc::math_edit::units(&equation.math.nodes);
        let pos = wordcraft_doc::math_edit::next_placeholder(&equation.math.nodes, &Default::default(), false).filter(|_| super::has_gaps(&equation.math.nodes)).unwrap_or_else(|| wordcraft_doc::math_edit::MathPos::new(Vec::new(), end));
        self.session.math = Some(MathEdit { at: at(), pos });
        self.blink.moved();
        self.say();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// How many points of the window one of the document's is. Set before it is drawn.
    pub fn set_zoom(&mut self, zoom: f32) {
        self.zoom = zoom.max(0.05);
    }

    /// The equation as it stands.
    pub fn equation(&self) -> Equation {
        let found = self.session.doc.para_at(&at()).and_then(|p| p.object_at(0).cloned());
        let (math, display) = match found {
            Some(InlineObject::Equation { mut math, display, linear }) => {
                // Shown as it is typed, its runs are its words.
                if math.linear {
                    (math.nodes, math.linear) = (wordcraft_doc::math::parse_linear(&linear), false);
                }
                (math, display)
            }
            _ => Default::default(),
        };
        Equation { math, display, size: self.size, color: self.color }
    }

    /// Its size as it stands, in points.
    pub fn measured(&mut self) -> (f32, f32) {
        let laid = self.session.layout();
        laid.equation_geom(&at(), 0).map_or((0., 0.), |(_, _, _, m)| (m.width, m.ascent + m.descent))
    }

    /// Done with: it is said as it stands, and its cards go.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.out) {
            return;
        }
        self.before = None;
        self.picker.update(cx, |p, cx| p.close(window, cx));
        cx.emit(EquationEvent::Done(self.equation()));
        cx.notify();
    }

    fn say(&self) {
        let display = matches!(self.session.doc.para_at(&at()).and_then(|p| p.object_at(0)), Some(InlineObject::Equation { display: true, .. }));
        self.now.set(Now { latex: self.session.math_latex, plain: self.session.math_normal_text, display });
    }

    /// Runs one of the engine's commands on it, those of its tools'
    /// (`owns`). Whether it was done.
    pub fn run(&mut self, cmd: &str, with: &Value, cx: &mut Context<Self>) -> bool {
        if !self.out {
            return false;
        }
        if cmd == "equation.exit" {
            self.out = false;
            cx.emit(EquationEvent::Done(self.equation()));
            cx.notify();
            return true;
        }
        self.before = None;
        let (was, held) = (self.session.rev(), self.session.math.clone());
        // It runs on the main thread, where a panic would take the app with it.
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match cmd {
            "edit.undo" => self.session.undo(),
            "edit.redo" => self.session.redo(),
            _ => self.session.run(cmd, with).is_ok(),
        }))
        .unwrap_or(false);
        // The caret stays in it: going out of its end, or undoing, leaves the engine's line.
        if self.session.math.is_none() {
            let nodes = self.equation().math.nodes;
            let end = wordcraft_doc::math_edit::MathPos::new(Vec::new(), wordcraft_doc::math_edit::units(&nodes));
            let pos = held.map_or(end, |m| wordcraft_doc::math_edit::clamp(&nodes, &m.pos));
            self.session.math = Some(MathEdit { at: at(), pos });
        }
        self.blink.moved();
        self.say();
        if self.session.rev() != was {
            cx.emit(EquationEvent::Changed);
        }
        cx.notify();
        done
    }

    /// A card of structures (`of`), of symbols or of ready-made equations,
    /// from under a tool.
    pub fn drop_card(&mut self, tool: &'static str, of: &str, under: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let fine = window.scale_factor();
        let ink = Rgba::from(cx.theme().foreground);
        let ink = [ink.r, ink.g, ink.b].iter().fold(0, |c, v| c << 8 | (v * 255.).round() as u32);
        let mut face = |key: &str, nodes: &dyn Fn() -> Arg, size: (f32, f32), pt: f32| {
            let made = self.small.entry((key.to_string(), ink)).or_insert_with(|| small(&nodes(), size, pt, fine, ink));
            Face::Plain(made.clone())
        };
        let cells = match of {
            "symbols" => {
                let mut seen = std::collections::HashSet::new();
                let cells = SYMBOL_SETS.iter().flat_map(|(_, s)| s.chars()).filter(|c| !c.is_whitespace() && seen.insert(*c)).map(|c| PickCell { key: c.to_string().into(), words: c.to_string().into(), face: Face::Letter(c.to_string().into()) }).collect();
                Cells { cells, across: 12, size: (28., 28.), named: false, chosen: None, more: Vec::new() }
            }
            "ready" => {
                let cells = BUILT_INS.iter().map(|(id, _, linear)| PickCell { key: (*linear).into(), words: (*linear).into(), face: face(id, &|| wordcraft_doc::math::parse_linear(linear), (312., 44.), 12.) }).collect();
                Cells { cells, across: 1, size: (320., 52.), named: false, chosen: None, more: Vec::new() }
            }
            _ => {
                let Some(gallery) = STRUCTURES.iter().find(|g| g.id == of) else { return };
                let all = gallery.sections.iter().flat_map(|(_, all)| all.iter());
                let cells = all.map(|s| PickCell { key: s.id.into(), words: s.linear.into(), face: face(s.id, &|| s.nodes(), (52., 40.), 11.) }).collect();
                Cells { cells, across: 5, size: (60., 48.), named: false, chosen: None, more: Vec::new() }
            }
        };
        self.picker.update(cx, |p, cx| p.open(tool, under, Card::Cells(cells), window, cx));
    }

    /// Said to the window's router as it is drawn.
    pub fn name(&self, scrollers: &crate::scroll::Scrollers, cx: &App) {
        self.picker.read(cx).name(scrollers);
    }

    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let m = e.keystroke.modifiers;
        let key = e.keystroke.key.as_str();
        if m.secondary(cx) && key == "z" {
            cx.stop_propagation();
            self.run(if m.shift { "edit.redo" } else { "edit.undo" }, &Value::Null, cx);
            return;
        }
        if m.secondary(cx) || m.alt || m.control || m.function && key.len() == 1 {
            return;
        }
        let (cmd, with) = match key {
            dir @ ("left" | "right" | "up" | "down" | "home" | "end") => ("equation.move", json!({ "dir": dir })),
            "backspace" => ("equation.backspace", json!({})),
            "delete" => ("equation.delete", json!({})),
            "enter" => ("equation.enter", json!({})),
            _ => return,
        };
        cx.stop_propagation();
        self.run(cmd, &with, cx);
    }

    fn typed(&mut self, text: &str, marked: bool, cx: &mut Context<Self>) {
        // What was composed until now goes, and what is now comes in its place.
        if let Some(before) = self.before.take() {
            self.session.doc = before.doc;
            self.session.math = before.math;
            self.session.touch();
        }
        let before = marked.then(|| Before { doc: self.session.doc.clone(), math: self.session.math.clone(), marked: text.encode_utf16().count() });
        if !text.is_empty() {
            self.run("equation.type", &json!({ "text": text }), cx);
        }
        self.before = before.filter(|b| b.marked > 0);
        cx.notify();
    }
}

/// A structure or an equation in the middle of a cell of `size` points.
fn small(nodes: &Arg, size: (f32, f32), pt: f32, scale: f32, ink: u32) -> Option<Arc<RenderImage>> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let equation = Equation { size: pt, ..Equation::of(nodes.clone()) };
        let doc = equation.document(2000., Align::Left);
        let laid = wordcraft_layout::layout(&doc, &mut wordcraft_layout::LayoutCache::new(), &Default::default());
        let fine = shot(&doc, &laid, &at(), scale, ink, true)?;
        // One wider or taller than its cell is drawn smaller.
        let by = (size.0 / fine.size.0).min(size.1 / fine.size.1).min(1.);
        let made = if by < 1. { shot(&doc, &laid, &at(), scale * by, ink, true)? } else { fine };
        let (w, h) = ((size.0 * scale).round() as u32, (size.1 * scale).round() as u32);
        let mut cell = image::RgbaImage::new(w, h);
        let (x, y) = (w.saturating_sub(made.picture.width()) / 2, h.saturating_sub(made.picture.height()) / 2);
        image::imageops::replace(&mut cell, &made.picture, x.into(), y.into());
        // The empty boxes are pale on a page, and small they would be lost.
        cell.pixels_mut().for_each(|p| p.0[3] = (u32::from(p.0[3]) * 8 / 5).min(255) as u8);
        draw::shown(cell)
    }))
    .ok()
    .flatten()
}

impl Focusable for EquationView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for EquationView {
    /// Its own size, at the corner the host puts it: `measured` by the zoom.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.out {
            return div().into_any_element();
        }
        let (zoom, ink) = (self.zoom, self.color.unwrap_or(self.ink));
        let scale = zoom * window.scale_factor();
        let key = (self.session.rev(), scale.to_bits(), ink);
        if self.drawn.as_ref().is_none_or(|d| d.0 != key) {
            let laid = self.session.layout();
            let made = shot(&self.session.doc, &laid, &at(), scale, ink, true);
            let made = made.and_then(|d| Some((key, draw::shown(d.picture)?, d.size, d.base)));
            if let Some((_, was, ..)) = std::mem::replace(&mut self.drawn, made) {
                cx.defer(move |cx| cx.drop_image(was, None));
            }
        }
        let laid = self.session.layout();
        let Some((_, picture, size_pt, base)) = self.drawn.clone() else { return div().into_any_element() };
        let caret = self.session.math.as_ref().and_then(|m| {
            let (_, _, _, math) = laid.equation_geom(&m.at, 0)?;
            let slot = math.slot(&m.pos.path, m.pos.off)?;
            Some((slot.x + 2., base - slot.y - slot.a, slot.a + slot.d))
        });
        let (w, h) = (px(size_pt.0 * zoom), px(size_pt.1 * zoom));
        let theme = cx.theme().clone();
        let entity = cx.entity();
        let focus = self.focus.clone();
        let blink = self.blink.caret(focus.is_focused(window), window);
        let caret_ink: Hsla = rgb(ink).into();
        let over = canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let Some((x, y, tall)) = caret else { return };
                let spot = Bounds::new(bounds.origin + point(px(x * zoom - 0.5), px(y * zoom)), size(px(1.), px((tall * zoom).max(8.))));
                window.handle_input(&focus, ElementInputHandler::new(spot, entity.clone()), cx);
                if let Some(blink) = &blink {
                    blink.paint(caret_ink, window, cx, move |ink, window| window.paint_quad(fill(spot, ink)));
                }
            },
        )
        .absolute()
        .inset_0();
        let room = window.viewport_size();
        let empty = self.equation().is_empty();
        div()
            .id("part-equation")
            .track_focus(&self.focus)
            .key_context(CONTEXT)
            .relative()
            .when(!empty, |d| d.w(w))
            .h(h)
            .cursor_text()
            .child(div().absolute().inset(px(-3.)).rounded(px(5.)).bg(theme.primary.opacity(0.09)))
            .map(|d| {
                if empty {
                    // What asks for one is in the window's language, and not the engine's.
                    let size = px(self.size * zoom * 0.8);
                    return d.child(div().h_full().flex().items_center().whitespace_nowrap().pl(px(3. * zoom)).text_size(size).text_color(caret_ink.opacity(0.45)).child(t("Type equation here.")));
                }
                d.child(img(ImageSource::Render(picture)).absolute().left_0().top_0().w(w).h(h))
            })
            .child(over)
            .on_key_down(cx.listener(Self::key))
            .on_action(cx.listener(|this, _: &NextPlace, _, cx| {
                this.run("equation.move", &json!({"dir": "next"}), cx);
            }))
            .on_action(cx.listener(|this, _: &LastPlace, _, cx| {
                this.run("equation.move", &json!({"dir": "prev"}), cx);
            }))
            .on_action(cx.listener(|this, _: &Leave, window, cx| {
                // A card that is out goes first.
                if this.picker.read(cx).out().is_some() {
                    return this.picker.update(cx, |p, cx| p.close(window, cx));
                }
                this.close(window, cx)
            }))
            .on_mouse_down(MouseButton::Left, {
                let entity = cx.entity();
                move |e, window, cx| {
                    cx.stop_propagation();
                    entity.update(cx, |this, cx| {
                        window.focus(&this.focus, cx);
                        this.press_at(e.position, cx);
                    });
                }
            })
            .child(self.placed(cx))
            .child(deferred(anchored().position(Point::default()).child(div().relative().w(room.width).h(room.height).child(self.picker.clone()))).with_priority(1))
            .into_any_element()
    }
}

thread_local! {
    /// Where the one written in was last drawn: there is one at a time.
    static STOOD: Cell<Bounds<Pixels>> = Cell::default();
}

impl EquationView {
    /// Notes where it stands, for the pointer.
    fn placed(&self, _: &mut Context<Self>) -> impl IntoElement {
        canvas(|bounds, _, _| STOOD.set(bounds), |_, _, _, _| ()).absolute().inset_0()
    }

    fn press_at(&mut self, at_px: Point<Pixels>, cx: &mut Context<Self>) {
        let from = at_px - STOOD.get().origin;
        let laid = self.session.layout();
        let Some((_, _, _, math)) = laid.equation_geom(&at(), 0) else { return };
        let (x, y) = (f32::from(from.x) / self.zoom - 2., f32::from(from.y) / self.zoom - 2.);
        if let Some(slot) = math.hit(x, math.ascent - y) {
            let pos = wordcraft_doc::math_edit::MathPos::new(slot.path.clone(), slot.off);
            self.before = None;
            self.session.math = Some(MathEdit { at: at(), pos });
            self.blink.moved();
            cx.notify();
        }
    }
}

impl EntityInputHandler for EquationView {
    fn text_for_range(&mut self, _: std::ops::Range<usize>, _: &mut Option<std::ops::Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        None
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: 0..0, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<std::ops::Range<usize>> {
        self.before.as_ref().map(|b| 0..b.marked)
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.before = None;
    }

    fn replace_text_in_range(&mut self, _: Option<std::ops::Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.typed(text, false, cx);
    }

    fn replace_and_mark_text_in_range(&mut self, _: Option<std::ops::Range<usize>>, text: &str, _: Option<std::ops::Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        self.typed(text, true, cx);
    }

    fn bounds_for_range(&mut self, _: std::ops::Range<usize>, spot: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        Some(spot)
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}

/// A view with equations in its boxes of words.
pub trait Writes: Ribbon {
    fn equation(&self) -> &Entity<EquationView>;
}

/// Whether a command is the equation's: the host's `Ribbon::command` gives it to `EquationView::run`.
pub fn owns(cmd: &str) -> bool {
    cmd.starts_with("equation.")
}

/// The page of tools of an equation, Word's own. The host's `sets` gives it
/// for the page of the thing in hand while `EquationView::is_out`.
pub fn page<V: Writes>(now: Now) -> Vec<Set<V>> {
    fn card<V: Writes>(v: &mut V, tool: &'static str, of: &'static str, window: &mut Window, cx: &mut Context<V>) {
        let Some(under) = v.anchors().borrow().get(tool).copied() else { return };
        v.equation().clone().update(cx, |e, cx| e.drop_card(tool, of, under, window, cx));
    }
    macro_rules! cards {
        ($(($id:literal, $icon:literal, $words:expr, $of:literal)),+ $(,)?) => {
            vec![$(call($id, $icon, $words, |v: &mut V, w, cx| card(v, $id, $of, w, cx))),+]
        };
    }
    let Now { latex, plain, display } = now;
    vec![
        set(Hue::Put, cards![
            ("part-eq-fraction", "icons/math-fraction.svg", phrase("Fraction|equation"), "fraction"),
            ("part-eq-script", "icons/superscript.svg", phrase("Script|equation"), "script"),
            ("part-eq-radical", "icons/square-root-2.svg", phrase("Radical"), "radical"),
            ("part-eq-integral", "icons/math-integral.svg", phrase("Integral"), "integral"),
            ("part-eq-sum", "icons/sum.svg", phrase("Large Operator"), "largeOperator"),
            ("part-eq-bracket", "icons/brackets.svg", phrase("Bracket|equation"), "bracket"),
            ("part-eq-function", "icons/math-sin.svg", phrase("Function"), "function"),
            ("part-eq-accent", "icons/math-accent.svg", phrase("Accent|equation"), "accent"),
            ("part-eq-limit", "icons/math-limit.svg", phrase("Limit and Log"), "limitLog"),
            ("part-eq-operator", "icons/math-equal-greater.svg", phrase("Operator"), "operator"),
            ("part-eq-matrix", "icons/matrix.svg", phrase("Matrix"), "matrix"),
        ]),
        set(Hue::Text, cards![
            ("part-eq-symbol", "icons/omega.svg", phrase("Symbol"), "symbols"),
            ("part-eq-ready", "icons/book-open.svg", phrase("Built-In Equations"), "ready"),
        ]),
        set(
            Hue::Data,
            vec![
                does("part-eq-plain", "icons/typography.svg", phrase("Normal Text"), "equation.normalText", json!({})).lit(plain),
                menu(
                    "part-eq-form",
                    "icons/code.svg",
                    phrase("Convert|equation"),
                    vec![
                        row("equation.convert", json!({"to": "professional"}), "icons/math-function.svg", t("Professional")),
                        row("equation.convert", json!({"to": "linear"}), "icons/code.svg", t("Linear|equation")),
                        Entry::Rule,
                        row_on("equation.inputFormat", json!({"format": "unicode"}), "icons/keyboard.svg", t("Unicode"), !latex),
                        row_on("equation.inputFormat", json!({"format": "latex"}), "icons/keyboard.svg", t("LaTeX"), latex),
                    ],
                ),
                does("part-eq-display", if display { "icons/align-left.svg" } else { "icons/align-center.svg" }, if display { phrase("Change to Inline") } else { phrase("Change to Display") }, "equation.display", json!({ "value": !display })),
            ],
        ),
        named(Hue::Plain, vec![does("part-eq-done", "icons/check.svg", phrase("Done (Esc)"), "equation.exit", json!({})).short(phrase("Done"))]),
    ]
}
