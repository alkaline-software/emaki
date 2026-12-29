//! A card of options: what Excel asks for in a dialog. Its lines are fields, choices that drop a menu, switches and small buttons; each has a key, and what the card is for (`Topic`, in `dialogs.rs`) reads them by it. A choice made or a switch turned may change the other lines at once, and nothing goes into the workbook before Done, but where a card says so.


use super::*;
use crate::menu::Entry;
use crate::naming::CARET;
use gpui_component::input::Enter;
use crate::office_ui::{button, drop_button, icon_w, strip_button, Lit};
use crate::widgets::Lights as _;
use crate::widgets::{choice_pill, float_shadow, press_round, row_button, run, swallow_click, Press, MENU_IN};

const CONTEXT: &str = "SheetForm";

gpui::actions!(sheet_form, [NextField, LastField, Leave]);

/// The window's own ⇥ and ⇧⇥ go through everything there is; in a card they stay in it.
fn bind_keys(cx: &mut App) {
    static BOUND: std::sync::Once = std::sync::Once::new();
    BOUND.call_once(|| cx.bind_keys([gpui::KeyBinding::new("tab", NextField, Some(CONTEXT)), gpui::KeyBinding::new("shift-tab", LastField, Some(CONTEXT)), gpui::KeyBinding::new("escape", Leave, Some(CONTEXT))]));
}

/// One thing in a line.
#[derive(Clone)]
pub(super) enum Part {
    /// Words typed, with what they are measured in after them.
    Field { key: &'static str, unit: &'static str },
    /// One of a list, by its key.
    Choice { key: &'static str, all: Vec<(SharedString, SharedString)>, icon: &'static str },
    /// On or off.
    Switch { key: &'static str },
    /// A small button with an icon alone, and what it is called.
    Button { act: &'static str, icon: &'static str, words: &'static str, live: bool },
    /// One of a few colors or marks, each to be pressed.
    Dots { key: &'static str, all: Vec<(SharedString, Dot)> },
    /// Words that are read.
    Said(SharedString),
    /// A formula being worked out, the `nth` of those gone into: what is next in it is underlined, and what came last leans.
    Worked { nth: usize, shown: gridcraft_engine::steps::Shown },
}

/// What is drawn on a small button: a color, or none, or a mark of a set.
#[derive(Clone)]
pub(super) enum Dot {
    Color(Option<Hsla>),
    Mark(String, usize),
}

pub(super) struct Line {
    /// What stands before it, where anything does.
    pub words: SharedString,
    pub parts: Vec<Part>,
    /// It cannot be used as the others stand.
    pub off: bool,
    /// What a press of the whole line does, and two of them, where it is a thing of a list; and whether that is chosen.
    pub press: Option<(&'static str, &'static str)>,
    pub lit: bool,
    /// Its words can be written over where they stand: what two presses on them do, the key the card holds them by while they are, and what stands after them and is no part of them.
    pub writes: Option<(&'static str, &'static str, SharedString)>,
}

impl Line {
    pub(super) fn written(mut self, act: &'static str, key: &'static str, after: impl Into<SharedString>) -> Line {
        self.writes = Some((act, key, after.into()));
        self
    }
}

pub(super) fn line(words: impl Into<SharedString>, parts: Vec<Part>) -> Line {
    Line { words: words.into(), parts, off: false, press: None, lit: false, writes: None }
}

/// A thing of a list: its name, which is pressed, and small buttons after it.
pub(super) fn thing(words: impl Into<SharedString>, press: (&'static str, &'static str), lit: bool, parts: Vec<Part>) -> Line {
    Line { words: words.into(), parts, off: false, press: Some(press), lit, writes: None }
}

/// The room about a formula being worked out, at its sides and over it, and how tall a line of it is.
const WORKED: (f32, f32, f32) = (9., 6., 18.);
/// The room a scroll bar has beside words.
const BESIDE: f32 = 12.;

/// The key a card says it by that one of its names is written over for a while: Escape puts it back, and the card stays.
pub(super) const WRITING: &str = "writing";

pub(super) fn field(key: &'static str) -> Part {
    Part::Field { key, unit: "" }
}

pub(super) fn switch(key: &'static str) -> Part {
    Part::Switch { key }
}

/// A choice among keys, each with its phrase.
pub(super) fn pick(key: &'static str, all: &[(&str, &'static str)]) -> Part {
    Part::Choice { key, all: all.iter().map(|(k, w)| (SharedString::from(k.to_string()), t(w).into())).collect(), icon: "icons/chevron-down.svg" }
}

/// The same with words of the workbook's own.
pub(super) fn pick_of(key: &'static str, all: Vec<(String, String)>) -> Part {
    Part::Choice { key, all: all.into_iter().map(|(k, w)| (k.into(), w.into())).collect(), icon: "icons/chevron-down.svg" }
}

/// A button at the card's foot.
#[derive(Clone)]
pub(super) struct Foot {
    pub act: &'static str,
    pub icon: &'static str,
    pub words: &'static str,
    pub press: Press,
    /// It does something as things stand.
    pub live: bool,
    /// What else it says at another time: it has the room for either, and nothing moves.
    pub or: Option<&'static str>,
}

/// What a card holds: by key, the words of a field, the key of a choice, or `1` for a switch that is on.
pub(super) type Held = std::collections::BTreeMap<&'static str, String>;

pub(super) struct Form<T> {
    pub topic: T,
    lines: Vec<Line>,
    pub(super) fields: HashMap<&'static str, Entity<InputState>>,
    pub(super) held: Held,
    feet: Vec<Foot>,
    at: Point<Pixels>,
    hung: Hung,
    wide: f32,
    /// How much of a line its words have.
    named: f32,
    born: Instant,
    rows: ScrollHandle,
    /// How far its lines are scrolled, by the wheel and as they are shown: a line that begins there is a whole one.
    along: (Cell<f32>, Cell<f32>),
    pub under: &'static str,
}

impl<T> Form<T> {
    /// Whether a line's words are being written over.
    fn writes(&self, l: &Line) -> bool {
        l.writes.as_ref().is_some_and(|w| self.fields.contains_key(w.1))
    }
}

/// A key made as a card is built (a line of a list), kept for good: there are as many as the longest list had lines.
pub(super) fn key_of(words: String) -> &'static str {
    thread_local!(static KEYS: RefCell<std::collections::HashSet<&'static str>> = RefCell::default());
    KEYS.with(|k| {
        let mut k = k.borrow_mut();
        if let Some(had) = k.get(words.as_str()) {
            return *had;
        }
        let new: &'static str = Box::leak(words.into_boxed_str());
        k.insert(new);
        new
    })
}

/// How a card is made.
pub(super) struct Plan {
    pub lines: Vec<Line>,
    pub held: Held,
    pub feet: Vec<Foot>,
    pub wide: f32,
    pub named: f32,
}

impl Plan {
    /// A card with one button, which does what it says.
    pub fn new(done: &'static str, held: Vec<(&'static str, String)>, lines: Vec<Line>) -> Plan {
        Plan { lines, held: held.into_iter().collect(), feet: vec![Foot { act: "done", icon: "icons/check.svg", words: done, press: Press::Primary, live: true, or: None }], wide: 340., named: 120. }
    }
    pub fn wide(mut self, wide: f32, named: f32) -> Plan {
        (self.wide, self.named) = (wide, named);
        self
    }
    /// One more button, before the last.
    pub fn foot(self, act: &'static str, icon: &'static str, words: &'static str) -> Plan {
        self.foot_if(act, icon, words, true)
    }
    /// The same where it may have nothing to do.
    pub fn foot_if(mut self, act: &'static str, icon: &'static str, words: &'static str, live: bool) -> Plan {
        let at = self.feet.len().saturating_sub(1);
        self.feet.insert(at, Foot { act, icon, words, press: Press::Quiet, live, or: None });
        self
    }
}

pub(super) fn flag(on: bool) -> String {
    if on { "1".into() } else { String::new() }
}

impl SheetPane {
    /// A card under a tool; under the same tool it was put away.
    pub(super) fn open_form(&mut self, topic: dialogs::Topic, under: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        // From the cells' own menu it stands where that did.
        let menu = if self.menu_at == Point::default() { self.frame.get().origin + point(px(8.), px(8.)) } else { self.menu_at };
        let at = self.anchors.borrow().get(under).map_or(menu, |b| b.bottom_left() + point(px(0.), px(6.)));
        self.form_at(topic, under, at, window, cx);
    }

    /// A card of a key's, under the chosen cell.
    pub(super) fn card_here(&mut self, kind: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let (r, c) = self.sel.active;
        let b = self.frame.get();
        let to = b.origin + self.cell_box(&self.geo(), r, c).bottom_left() + point(px(0.), px(6.));
        // Where the cell is out of sight it stands in the grid's corner.
        let to = if b.contains(&to) { to } else { b.origin + point(px(8.), px(8.)) };
        self.form_at(dialogs::Topic::of(kind), "cells", to, window, cx);
    }

    pub(super) fn form_at(&mut self, topic: dialogs::Topic, under: &'static str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(plan) = self.plan(&topic, None) else { return };
        bind_keys(cx);
        self.pop = None;
        self.form = Some(Form { topic, lines: vec![], fields: HashMap::new(), held: plan.held.clone(), feet: vec![], at, hung: Hung::default(), wide: plan.wide, named: plan.named, born: Instant::now(), rows: ScrollHandle::new(), along: Default::default(), under });
        self.form_set(plan, window, cx);
        self.form_first(window, cx);
        cx.notify();
    }

    /// The card's lines made again from what it holds.
    pub(super) fn form_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let held = self.form_held(cx);
        let Some(topic) = self.form.as_ref().map(|f| f.topic.clone()) else { return };
        if let Some(plan) = self.plan(&topic, Some(&held)) {
            self.form_set(plan, window, cx);
        }
        cx.notify();
    }

    fn form_set(&mut self, plan: Plan, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut f) = self.form.take() else { return };
        let keys: Vec<&'static str> = plan.lines.iter().flat_map(|l| &l.parts).filter_map(|p| if let Part::Field { key, .. } = p { Some(*key) } else { None }).chain(plan.lines.iter().filter_map(|l| l.writes.as_ref().map(|w| w.1).filter(|k| plan.held.contains_key(k)))).collect();
        f.fields.retain(|k, _| keys.contains(k));
        for key in keys {
            let value = plan.held.get(key).cloned().unwrap_or_default();
            match f.fields.get(key) {
                Some(had) if had.read(cx).value().as_ref() == value => {}
                Some(had) => had.clone().update(cx, |s, cx| s.set_value(value, window, cx)),
                None => {
                    let new = cx.new(|cx| InputState::new(window, cx).masked(key.starts_with("password")));
                    new.update(cx, |s, cx| s.set_value(value, window, cx));
                    cx.subscribe_in(&new, window, |this, _, e: &InputEvent, window, cx| {
                        if matches!(e, InputEvent::PressEnter { .. }) {
                            this.form_act("done", window, cx);
                        }
                    })
                    .detach();
                    f.fields.insert(key, new);
                }
            }
        }
        (f.lines, f.held, f.feet, f.wide, f.named) = (plan.lines, plan.held, plan.feet, plan.wide, plan.named);
        self.form = Some(f);
    }

    /// The first field has the keyboard, or the card where it has none.
    fn form_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.form.as_ref() else { return };
        let named = f.lines.iter().find_map(|l| f.fields.get(l.writes.as_ref()?.1)).cloned();
        let first = f.lines.iter().filter(|l| !l.off).flat_map(|l| &l.parts).find_map(|p| if let Part::Field { key, .. } = p { f.fields.get(key) } else { None }).cloned();
        match named.or(first) {
            Some(first) => first.update(cx, |s, cx| {
                s.focus(window, cx);
                s.select_all(window, cx);
            }),
            None => window.focus(&self.form_focus, cx),
        }
    }

    /// What the card holds as it stands.
    pub(super) fn form_held(&self, cx: &App) -> Held {
        let Some(f) = self.form.as_ref() else { return Held::new() };
        let mut held = f.held.clone();
        for (k, field) in &f.fields {
            held.insert(k, field.read(cx).value().trim().to_string());
        }
        held
    }

    pub(super) fn form_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.refer_home(window, cx);
        let was = self.form.take().is_some();
        if was {
            window.focus(&self.focus_handle(cx), cx);
            cx.notify();
        }
        was
    }

    /// One of the card's buttons.
    pub(super) fn form_act(&mut self, act: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.refer_home(window, cx);
        let held = self.form_held(cx);
        let Some(topic) = self.form.as_ref().map(|f| f.topic.clone()) else { return };
        match self.answer_form(&topic, act, &held, window, cx) {
            dialogs::Then::Close => {
                self.form_close(window, cx);
            }
            dialogs::Then::Stay => {}
            dialogs::Then::Again(held) => {
                let writing = held.get(WRITING).is_some_and(|w| !w.is_empty());
                if let Some(plan) = self.plan(&topic, Some(&held)) {
                    self.form_set(plan, window, cx);
                }
                if writing {
                    self.form_first(window, cx);
                } else if self.form.as_ref().is_some_and(|f| f.fields.is_empty()) {
                    window.focus(&self.form_focus, cx);
                }
            }
            dialogs::Then::On(topic) => {
                if let Some(f) = self.form.as_ref() {
                    let (under, at) = (f.under, f.at);
                    self.form_at(topic, under, at, window, cx);
                }
            }
        }
        cx.notify();
    }

    fn form_hold(&mut self, key: &'static str, value: String, window: &mut Window, cx: &mut Context<Self>) {
        self.refer_home(window, cx);
        let mut held = self.form_held(cx);
        held.insert(key, value);
        if let Some(f) = self.form.as_mut() {
            f.held = held;
        }
        self.form_again(window, cx);
    }

    /// A choice made in a menu the card dropped, `key` and the place of the choice.
    pub(super) fn form_picked(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((key, ix)) = id.rsplit_once(' ').and_then(|(k, ix)| Some((k, ix.parse::<usize>().ok()?))) else { return };
        let found = self.form.as_ref().and_then(|f| {
            f.lines.iter().flat_map(|l| &l.parts).find_map(|p| match p {
                Part::Choice { key: k, all, .. } if *k == key => Some((*k, all.get(ix)?.0.to_string())),
                _ => None,
            })
        });
        if let Some((key, value)) = found {
            self.form_hold(key, value, window, cx);
        }
    }

    fn form_drop(&mut self, key: &'static str, cx: &mut Context<Self>) {
        let Some(f) = self.form.as_ref() else { return };
        let Some((all, icon)) = f.lines.iter().flat_map(|l| &l.parts).find_map(|p| match p {
            Part::Choice { key: k, all, icon } if *k == key => Some((all.clone(), *icon)),
            _ => None,
        }) else {
            return;
        };
        let now = f.held.get(key).cloned().unwrap_or_default();
        let Some(under) = self.anchors.borrow().get(key).copied() else { return };
        let icon = if icon == "icons/chevron-down.svg" { "icons/chevron-right.svg" } else { icon };
        let rows = all.into_iter().enumerate().map(|(i, (k, words))| Entry::Choice { id: format!("{key} {i}").into(), icon, label: words, picture: false, chosen: *k == *now }).collect();
        self.menus.show_under("sheet-form", under, rows);
        cx.notify();
    }

    fn form_next(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.form.as_ref() else { return };
        let all: Vec<Entity<InputState>> = f.lines.iter().filter(|l| !l.off).flat_map(|l| &l.parts).filter_map(|p| if let Part::Field { key, .. } = p { f.fields.get(key).cloned() } else { None }).collect();
        if all.is_empty() {
            return;
        }
        let n = all.len();
        let rows = f.rows.clone();
        let at: Vec<usize> = f.lines.iter().enumerate().filter(|(_, l)| !l.off).flat_map(|(i, l)| l.parts.iter().filter(|p| matches!(p, Part::Field { .. })).map(move |_| i)).collect();
        let here = all.iter().position(|f| f.read(cx).focus_handle(cx).is_focused(window)).unwrap_or(0);
        let to = if on { (here + 1) % n } else { (here + n - 1) % n };
        // It is brought into sight.
        if let Some(i) = at.get(to) {
            rows.scroll_to_item(*i);
        }
        cx.notify();
        all[to].update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
    }

    pub(super) fn form_scroller(&self) -> Option<ScrollHandle> {
        self.form.as_ref().map(|f| f.rows.clone())
    }

    /// A line's words, or the field in their place while they are written. With `room` they have no more of it than they take.
    fn form_words(&self, f: &Form<dialogs::Topic>, l: &Line, cx: &mut Context<Self>) -> AnyElement {
        let Some((act, key, after)) = l.writes.clone() else { return l.words.clone().into_any_element() };
        let Some(field) = f.fields.get(key) else {
            let words = SharedString::from(format!("{}{after}", l.words));
            return match l.press {
                Some(_) => words.into_any_element(),
                None => div()
                    .id(act)
                    .truncate()
                    .child(words)
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        if e.click_count() == 2 {
                            swallow_click(window, cx);
                            this.form_act(act, window, cx);
                        }
                    }))
                    .into_any_element(),
            };
        };
        let own = div().flex_1().min_w_0().mr(px(-CARET)).cursor_text()
            // Return is done with the name, and the card stays.
            .on_action(|_: &Enter, _, _| {})
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(Input::new(field).in_place());
        h_flex().w_full().child(own).when(!after.is_empty(), |d| d.child(div().flex_shrink_0().child(after))).into_any_element()
    }

    fn form_part(&self, f: &Form<dialogs::Topic>, p: &Part, off: bool, on_line: bool, wide: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        match p {
            Part::Field { key, unit } => {
                let Some(field) = f.fields.get(key) else { return div().into_any_element() };
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(6.))
                    .child(div().flex_1().min_w_0().child(Input::new(field).small().focus_bordered(true).disabled(off)))
                    .when(!unit.is_empty(), |d| d.child(div().flex_shrink_0().text_size(px(12.)).text_color(theme.muted_foreground).child(*unit)))
                    .into_any_element()
            }
            Part::Choice { key, all, .. } => {
                let now = f.held.get(key).cloned().unwrap_or_default();
                let words = all.iter().find(|(k, _)| **k == *now).map(|(_, w)| w.clone()).unwrap_or_default();
                let key = *key;
                div()
                    .flex_1()
                    .min_w_0()
                    .child(drop_button(key, "", words.clone(), words, (wide, 1.), !off, &self.anchors, &theme).w_full().on_click(cx.listener(move |this, _, window, cx| {
                        swallow_click(window, cx);
                        if !off {
                            this.form_drop(key, cx);
                        }
                    })))
                    .into_any_element()
            }
            Part::Switch { key } => {
                let (key, on) = (*key, f.held.get(key).is_some_and(|v| !v.is_empty()));
                self.motion.switch_live(key, on, !off, Rc::new(move |this: &mut Self, on, window, cx| this.form_hold(key, flag(on), window, cx)), cx)
            }
            Part::Button { act, icon, words, live } => {
                let act = *act;
                let live = *live && !off;
                // On a line that is pressed itself, no plate of its own.
                let one = if on_line { row_button(act, icon, t(words), (button(), icon_w()), live, &theme) } else { strip_button(act, icon, t(words), Lit::Off, live, &theme) };
                one.on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    if live {
                        this.form_act(act, window, cx);
                    }
                }))
                .into_any_element()
            }
            Part::Dots { key, all } => {
                let now = f.held.get(key).cloned().unwrap_or_default();
                let key = *key;
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .children(all.iter().enumerate().map(|(i, (value, dot))| {
                        let (value, on, dot, inner) = (value.clone(), **value == *now, dot.clone(), theme.clone());
                        div()
                            .id((SharedString::from(format!("form-dot-{key}")), i))
                            .size(px(24.))
                            .flex_shrink_0()
                            .rounded(px(6.))
                            .border_2()
                            .border_color(if on { theme.primary } else { gpui::transparent_black() })
                            .lights(format!("form-dot-{key}-{i}"), theme.foreground.opacity(0.08))
                            .cursor_pointer()
                            .child(
                                canvas(
                                    |_, _, _| (),
                                    move |b, _, window, _| {
                                        let b = b.dilate(px(-2.));
                                        match &dot {
                                            Dot::Color(c) => {
                                                let ground = c.unwrap_or(gpui::white());
                                                window.paint_quad(fill(b, ground).corner_radii(px(3.)));
                                                window.paint_quad(outline(b, inner.border, gpui::BorderStyle::Solid).border_widths(px(1.)).corner_radii(px(3.)));
                                                if c.is_none() {
                                                    let mut line = gpui::PathBuilder::stroke(px(1.2));
                                                    line.move_to(b.bottom_left());
                                                    line.line_to(b.top_right());
                                                    if let Ok(p) = line.build() {
                                                        window.paint_path(p, inner.danger);
                                                    }
                                                }
                                            }
                                            Dot::Mark(set, at) => super::paint::paint_icon(set, *at, b, &inner, window),
                                        }
                                    },
                                )
                                .size_full(),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                swallow_click(window, cx);
                                this.form_hold(key, value.to_string(), window, cx);
                            }))
                    }))
                    .into_any_element()
            }
            Part::Said(words) => div().flex_1().min_w_0().truncate().text_size(px(12.5)).text_color(theme.foreground).child(words.clone()).into_any_element(),
            Part::Worked { nth, shown } => {
                let scroll = self.worked_scroll(*nth);
                use gpui::{FontStyle, HighlightStyle, UnderlineStyle};
                let mut looks: Vec<(std::ops::Range<usize>, HighlightStyle)> = vec![];
                let next = HighlightStyle { color: Some(theme.primary), underline: Some(UnderlineStyle { thickness: px(1.), color: Some(theme.primary), wavy: false }), ..Default::default() };
                let last = HighlightStyle { font_style: Some(FontStyle::Italic), ..Default::default() };
                // What came last may stand in what is next, or be all of it.
                match (shown.next, shown.last) {
                    (Some((a, z)), Some((b, y))) if b >= a && y <= z => looks.extend([(a..b, next), (b..y, next.highlight(last)), (y..z, next)]),
                    (n, l) => {
                        looks.extend(n.map(|(a, z)| (a..z, next)));
                        looks.extend(l.map(|(b, y)| (b..y, last)));
                    }
                }
                looks.retain(|(r, _)| !r.is_empty());
                looks.sort_by_key(|(r, _)| r.start);
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .rounded(px(6.))
                    .bg(theme.foreground.opacity(0.045))
                    .child(
                        div()
                            .id(SharedString::from(format!("sheet-worked-{}-{}", shown.sheet, shown.at.a1())))
                            .size_full()
                            .pl(px(WORKED.0))
                            .pr(px(WORKED.0.max(BESIDE)))
                            .py(px(WORKED.1))
                            .text_size(px(12.5))
                            .line_height(px(WORKED.2))
                            .text_color(theme.foreground)
                            .overflow_y_scroll()
                            .track_scroll(&scroll)
                            .child(gpui::StyledText::new(shown.words.clone()).with_highlights(looks)),
                    )
                    .flashing_scrollbar(&scroll)
                    .into_any_element()
            }
        }
    }

    /// Where the formula `nth` being worked out is scrolled to.
    fn worked_scroll(&self, nth: usize) -> ScrollHandle {
        let working = self.working.borrow();
        let Some(mut all) = working.as_ref().map(|w| w.scrolls.borrow_mut()) else { return ScrollHandle::new() };
        while all.len() <= nth {
            all.push(ScrollHandle::new());
        }
        all[nth].clone()
    }

    pub(super) fn worked_scrollers(&self) -> Vec<ScrollHandle> {
        self.form.as_ref().and(self.working.borrow().as_ref()).map_or_else(Vec::new, |w| w.scrolls.borrow().clone())
    }

    /// How tall the room of a formula being worked out is: its lines, and never less than it had.
    fn worked_tall(&self, nth: usize, words: &str, wide: f32, window: &Window) -> f32 {
        let style = window.text_style();
        let run = TextRun { len: words.len(), font: style.font(), color: style.color, background_color: None, underline: None, strikethrough: None };
        let lines = window.text_system().shape_text(words.to_string().into(), px(12.5), &[run], Some(px(wide - WORKED.0 - WORKED.0.max(BESIDE) - 1.)), None).map_or(1, |all| all.iter().map(|l| l.wrap_boundaries().len() + 1).sum::<usize>());
        let now = lines.clamp(1, 10) as f32 * WORKED.2 + 2. * WORKED.1;
        let working = self.working.borrow();
        let Some(mut had) = working.as_ref().map(|w| w.tall.borrow_mut()) else { return now };
        while had.len() <= nth {
            had.push(0.);
        }
        had[nth] = had[nth].max(now);
        had[nth]
    }

    pub(super) fn render_form(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let f = self.form.as_ref()?;
        let (amount, moving) = run(f.born, MENU_IN);
        if moving {
            window.request_animation_frame();
        }
        let room = window.viewport_size();
        // The words before the fields, and those before a switch, have the room they take, and the card as much more.
        let said = |l: &&Line| crate::ribbon::measure(&l.words, 12., FontWeight::NORMAL, cx) + 2.;
        let (switched, others): (Vec<&Line>, Vec<&Line>) = f.lines.iter().filter(|l| l.press.is_none() && !l.words.is_empty()).partition(|l| matches!(l.parts[..], [Part::Switch { .. }]));
        let most = others.iter().map(said).fold(0f32, f32::max).min(f.named.max(120.) * 1.6);
        let named = if f.named > 0. { f.named.max(most) } else { most };
        let wide = (f.wide + named - f.named).max(switched.iter().map(said).fold(0f32, f32::max).min(460.) + 72.).min(f32::from(room.width) - 24.);
        let named = named.min(wide * 0.45);
        let mut tall = vec![];
        let rows: Vec<AnyElement> = f
            .lines
            .iter()
            .map(|l| {
                if l.parts.is_empty() && l.words.is_empty() {
                    tall.push(7.);
                    return div().h(px(1.)).flex_shrink_0().my(px(3.)).bg(theme.border).into_any_element();
                }
                let lone = l.words.is_empty();
                let left = wide - 24. - if lone { 0. } else { named + 8. };
                if let [Part::Worked { nth, shown }] = &l.parts[..] {
                    let high = self.worked_tall(*nth, &shown.words, left, window);
                    tall.push(high);
                    return h_flex()
                        .h(px(high))
                        .flex_shrink_0()
                        .gap(px(8.))
                        .items_start()
                        .child(div().w(px(named)).flex_shrink_0().pt(px(WORKED.1)).truncate().text_size(px(12.)).line_height(px(WORKED.2)).text_color(theme.muted_foreground).child(l.words.clone()))
                        .child(self.form_part(f, &l.parts[0], false, false, left, cx))
                        .into_any_element();
                }
                tall.push(28.);
                if let Some((once, twice)) = l.press {
                    return h_flex()
                        .id(once)
                        .h(px(28.))
                        .flex_shrink_0()
                        .gap(px(4.))
                        .pl(px(8.))
                        .rounded(px(6.))
                        .when(l.lit, |d| d.bg(theme.primary.opacity(0.14)))
                        .lights(once, if l.lit { theme.primary.opacity(0.22) } else { theme.foreground.opacity(0.06) })
                        .cursor_pointer()
                        .child(div().flex_1().min_w_0().when(!f.writes(l), |d| d.truncate()).text_size(px(12.5)).text_color(theme.foreground).opacity(if l.off { 0.5 } else { 1. }).child(self.form_words(f, l, cx)))
                        .children(l.parts.iter().map(|p| self.form_part(f, p, false, true, 0., cx)))
                        .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                            swallow_click(window, cx);
                            this.form_act(if e.click_count() > 1 { twice } else { once }, window, cx);
                        }))
                        .into_any_element();
                }
                let each = left / l.parts.iter().filter(|p| !matches!(p, Part::Button { .. } | Part::Switch { .. })).count().max(1) as f32;
                // A switch stands at the line's end, and its words have the rest.
                let switched = matches!(l.parts[..], [Part::Switch { .. }]);
                h_flex()
                    .min_h(px(28.))
                    .flex_shrink_0()
                    .gap(px(8.))
                    .items_center()
                    .when(!lone, |d| {
                        d.child(div().map(|d| if switched { d.flex_1().min_w_0() } else { d.w(px(named)).flex_shrink_0() }).when(!f.writes(l), |d| d.truncate()).text_size(px(12.)).text_color(theme.muted_foreground).opacity(if l.off { 0.5 } else { 1. }).child(self.form_words(f, l, cx)))
                    })
                    .children(l.parts.iter().map(|p| self.form_part(f, p, l.off, false, each, cx)))
                    .into_any_element()
            })
            .collect();
        // As many of the lines as there is room for under where the card stands, and none of them in part.
        let free = f32::from(room.height - f.hung.moved(f.at).y) - 78.;
        let free = if free < 200. { (f32::from(room.height) - 94.).min(420.) } else { free };
        let every = tall.clone();
        let whole = tall.iter().sum::<f32>() + 4. * tall.len().saturating_sub(1) as f32;
        let mut high = whole;
        while high > free && !tall.is_empty() {
            high -= tall.pop().unwrap_or(0.) + 4.;
            // A rule under the last of them would say nothing.
            while tall.last() == Some(&7.) {
                high -= tall.pop().unwrap_or(0.) + 4.;
            }
        }
        // Scrolled, the first of them is a whole one too: what the wheel moved adds up, and the lines go on by lines. After the last there is as much empty room as that takes.
        let mut starts = vec![0f32];
        for t in &every {
            starts.push(starts[starts.len() - 1] + t + 4.);
        }
        let past = (whole - high).max(0.);
        let last = starts.iter().copied().find(|s| *s >= past - 0.5).unwrap_or(0.);
        if past > 0. {
            let (raw, shown) = &f.along;
            let to = (raw.get() - f32::from(f.rows.offset().y) - shown.get()).clamp(0., last);
            raw.set(to);
            let near = starts.iter().copied().filter(|s| *s <= last + 0.5).min_by(|a, b| (a - to).abs().total_cmp(&(b - to).abs())).unwrap_or(0.);
            shown.set(near);
            f.rows.set_offset(point(px(0.), px(-near)));
        }
        let spare = (last - past).max(0.);
        // A last one there is not all of is under the card's own ground.
        let cover = if past > 0. {
            let from = f.along.1.get();
            let end = starts.iter().zip(&every).map(|(s, t)| s + t).filter(|e| *e <= from + high + 0.5).fold(from, f32::max);
            let end = if end + 0.5 >= whole { from + high } else { end };
            (from + high - end).max(0.)
        } else {
            0.
        };
        // A line at an edge past which there are more.
        let edges = {
            let (rows, ink) = (f.rows.clone(), theme.border);
            canvas(
                |_, _, _| (),
                move |b, _, window, _| {
                    let (gone, all) = (-rows.offset().y, rows.max_offset().y);
                    for (on, y) in [(gone > px(1.), b.top() - px(2.)), (all - gone > px(4.), b.bottom() + px(2.))] {
                        if on {
                            window.paint_quad(fill(Bounds::new(point(b.left(), y), size(b.size.width, px(1.))), ink));
                        }
                    }
                },
            )
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .right(px(12.))
        };
        let feet = h_flex().when(!f.lines.is_empty(), |d| d.pt(px(6.))).gap(px(8.)).justify_end().flex_wrap().children(f.feet.iter().cloned().map(|b| {
            let act = b.act;
            // As wide as it is with its other word.
            let more = b.or.map_or(0., |or| (crate::ribbon::measure(t(or), 12.5, FontWeight::NORMAL, cx) - crate::ribbon::measure(t(b.words), 12.5, FontWeight::NORMAL, cx)).max(0.) / 2.);
            let pill = choice_pill(SharedString::from(format!("sheet-form-{act}")), b.icon, t(b.words), b.press, false, &theme);
            if !b.live {
                return crate::widgets::dimmed(pill, true);
            }
            pill.on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                this.form_act(act, window, cx);
            }))
            .when(more > 0., |d| d.pl(px(12. + more)).pr(px(12. + more)))
            .into_any_element()
        }));
        let card = v_flex()
            .id("sheet-form")
            .track_focus(&self.form_focus)
            .w(px(wide))
            .p(px(12.))
            .rounded(px(10.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow(float_shadow(&theme))
            // While cells are drawn over with the pointer, those under the card are seen through it.
            .opacity(if matches!(self.grab, Some(Grab::Refer(..))) { 0.35 } else { amount })
            .occlude()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &NextField, window, cx| this.form_next(true, window, cx)))
            .on_action(cx.listener(|this, _: &LastField, window, cx| this.form_next(false, window, cx)))
            // As a binding of its own: the window's Escape is one too, and comes before any key that is listened for.
            .on_action(cx.listener(|this, _: &Leave, window, cx| {
                let mut held = this.form_held(cx);
                if held.insert(WRITING, String::new()).is_some_and(|w| !w.is_empty()) {
                    if let Some(f) = this.form.as_mut() {
                        f.held = held;
                    }
                    this.form_again(window, cx);
                    window.focus(&this.form_focus, cx);
                } else {
                    this.form_close(window, cx);
                }
            }))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                let m = e.keystroke.modifiers;
                match e.keystroke.key.as_str() {
                    "enter" if !m.modified() => this.form_act("done", window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            // The bar of a long one stands in the card's own margin, beside the lines.
            .child(div().relative().mr(px(-12.)).child(v_flex().id("sheet-form-rows").pr(px(12.)).gap(px(4.)).max_h(px(high)).overflow_y_scroll().track_scroll(&f.rows).children(rows).when(spare > 0.5, |d| d.child(div().h(px(spare)).mt(px(-4.)).flex_shrink_0()))).when(cover > 0.5, |d| d.child(div().absolute().left_0().right(px(12.)).bottom_0().h(px(cover)).bg(theme.popover))).child(edges).flashing_scrollbar(&f.rows))
            .child(feet);
        let sheet = press_round("sheet-form-off", room, self.refer_room(window), cx.listener(|this, _, window, cx| {
            if this.menus.open.is_none() {
                // A name left for something else keeps what was written.
                if this.form_held(cx).get(WRITING).is_some_and(|w| !w.is_empty()) {
                    this.form_act("done", window, cx);
                }
                this.form_close(window, cx);
            }
        }));
        Some(
            deferred(div().child(anchored().position(Point::default()).child(sheet)).child(anchored().position(f.hung.moved(f.at)).hangs_on(&f.hung, f.at).snap_to_window_with_margin(px(8.)).child(card)))
                .with_priority(1)
                .into_any_element(),
        )
    }
}

