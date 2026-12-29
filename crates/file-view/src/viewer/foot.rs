//! The foot of the window, under the sheet: what a file says of itself and how
//! large it is. What two kinds of file both have stands at one place in both:
//! the place in it (its page, or the caret's line) and the language its
//! spelling is checked in at the left, its words in the window's middle, how a
//! text is written and the zoom at the right. A deck has its notes, its
//! comments and its show before the zoom, a workbook its sheets and the figures
//! of what is chosen (`sheet/strip.rs`). The other ways a document, a sheet or
//! a deck can be seen are on its page of looking (View): in the foot they were
//! four buttons that hardly anyone pressed.
//!
//! In a narrow window nothing is lost: each kind of thing goes into one button
//! that drops all of it (`Form`, `TEXTS`, `BOOKS`), one after another.

use gpui_component::input::{Escape, Input, InputEvent, InputState};

use std::sync::Arc;

use super::*;
use crate::i18n::{phrase, tf, thousands};
use crate::menu::Entry;
use crate::ribbon::measure;
use crate::size::Fit;
use crate::touch::by;
use crate::widgets::{anchor, chosen, next_frame, Anchors, Lights as _};

/// How tall it stands, its line included: a control, and as much over and
/// under it as at the two ends.
pub(crate) const FOOT_H: f32 = 1. + CONTROL_H + 2. * ENDS;
/// A control in it, its words, and the room at its two ends.
pub(crate) const CONTROL_H: f32 = by(20., 36.);
const WORDS: f32 = by(11.5, 15.);
const ENDS: f32 = 5.;
/// The corners of a control.
pub(crate) const ROUND: f32 = by(5., 8.);
/// Round a control's words, and between two controls.
const PAD: f32 = by(6., 8.);
const APART: f32 = 4.;
/// A button of one icon, and the icon.
pub(crate) const BUTTON: f32 = by(22., 40.);
const ICON: f32 = by(13., 18.);
/// One that drops what others stood there for: its icon and an arrow.
pub(crate) const FOLDED: f32 = by(34., 54.);
/// Round the number of the page, and what of it is the caret's.
const BOX: f32 = by(5., 8.);
const CARET: f32 = 2.;
/// A pause in the typing before its words are counted again.
const PDF_AFTER: std::time::Duration = std::time::Duration::from_millis(800);
const COUNT_AFTER: std::time::Duration = std::time::Duration::from_millis(300);

/// The menus it drops.
pub(super) const ZOOM: &str = "foot-zoom";
pub(super) const LANGUAGE: &str = "foot-language";
pub(super) const SAID: &str = "foot-said";

/// The sizes offered, in percent.
const SIZES: [u16; 9] = [50, 75, 90, 100, 125, 150, 200, 300, 400];

/// How much of each kind of thing stands there by itself. What does not is one
/// press away, in the button of its kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Form {
    /// The names beside the icons: the language's, the encoding's, the notes'.
    pub names: bool,
    /// The zoom's two buttons.
    pub steps: bool,
    /// The count of words, in words.
    pub count: bool,
    /// The size by its name; else its percent.
    pub size: bool,
    /// A workbook's figures: 2 all of them, 1 the first, 0 a sign.
    pub figures: u8,
    /// Its sheets side by side.
    pub tabs: bool,
}

const WHOLE: Form = Form { names: true, steps: true, count: true, size: true, figures: 2, tabs: true };

/// What gives way, one after another.
const TEXTS: [Form; 5] = {
    let a = Form { names: false, ..WHOLE };
    let b = Form { steps: false, ..a };
    let c = Form { count: false, ..b };
    [WHOLE, a, b, c, Form { size: false, ..c }]
};
const BOOKS: [Form; 7] = {
    let a = Form { figures: 1, ..WHOLE };
    let b = Form { steps: false, ..a };
    let c = Form { names: false, ..b };
    let d = Form { figures: 0, ..c };
    let e = Form { size: false, ..d };
    [WHOLE, a, b, c, d, e, Form { tabs: false, ..e }]
};

/// A button of one kind of file's: a part of it that is out or away, or what is
/// done with it.
#[derive(Clone, Copy)]
pub(crate) struct Press {
    pub id: &'static str,
    pub icon: &'static str,
    pub words: &'static str,
    pub on: bool,
}

/// Where in the file, of how much of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PageAt {
    /// From 1.
    pub here: usize,
    pub all: usize,
}

/// How large the file shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SizeNow {
    pub fit: Fit,
    pub percent: f32,
    /// What it calls the size it opens at, which goes with the window; none
    /// for a text, which has the size its kind is set in, a picture, and a
    /// table, which is at 100%.
    pub fits: Option<&'static str>,
    /// Whether it can be as wide as the window.
    pub wide: bool,
    /// What it calls all of a page in view, where that is another size.
    pub whole: Option<&'static str>,
}

impl SizeNow {
    /// The size by its name, or by its percent.
    fn said(&self) -> String {
        match (self.fit, self.fits, self.whole) {
            (Fit::Page, Some(name), _) | (Fit::Whole, _, Some(name)) => t(name).into(),
            (Fit::Width, ..) => t("Fit Width").into(),
            _ => crate::size::said(self.percent),
        }
    }
}

/// What of the foot is kept from one draw to the next.
#[derive(Default)]
pub(super) struct Foot {
    /// The bottom corners of its first control and its last.
    ends: (f32, f32),
    form: Option<Form>,
    pub(super) at: Anchors,
    /// The field a page's number is typed in, while it is.
    field: Option<(Entity<InputState>, Subscription)>,
    tally: Tally,
}

/// The words of a text, counted off the window's thread once the typing rests.
#[derive(Default)]
struct Tally {
    of: Option<(EntityId, u64)>,
    words: Option<usize>,
    counting: Option<Task<()>>,
    /// What is chosen in a document is asked again once it has stood still.
    again: Option<Task<()>>,
}

/// One thing in it, with how wide it is.
struct Piece {
    wide: f32,
    el: Stateful<Div>,
}

/// So much of a thing on its way in or out.
fn part(share: f32, piece: Piece) -> Option<AnyElement> {
    match share {
        s if s <= 0.02 => None,
        s if s >= 1. => Some(piece.el.into_any_element()),
        s => Some(div().flex_shrink_0().w(px(piece.wide * s)).overflow_hidden().opacity(s).child(piece.el).child(next_frame()).into_any_element()),
    }
}

/// A control with words in it: lit whole under the pointer.
pub(crate) fn control(id: &'static str, live: bool, theme: &gpui_component::Theme) -> Stateful<Div> {
    h_flex()
        .id(id)
        .relative()
        .flex_shrink_0()
        .h(px(CONTROL_H))
        .rounded(px(ROUND))
        .items_center()
        .whitespace_nowrap()
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            // The keyboard stays with the file.
            window.prevent_default();
            cx.stop_propagation()
        })
        .when(live, |d| d.cursor_pointer().lights(id, theme.foreground.opacity(0.07)))
}

fn button(id: &'static str, icon: &'static str, words: String, theme: &gpui_component::Theme) -> Stateful<Div> {
    control(id, true, theme).w(px(BUTTON)).justify_center().managed_tooltip(move |window, cx| tip(words.clone(), window, cx)).child(Icon::default().path(icon).with_size(px(ICON)))
}

/// The inside of a button that drops what others stood there for.
pub(crate) fn folded(d: Stateful<Div>, icon: &'static str) -> Stateful<Div> {
    d.w(px(FOLDED)).justify_center().gap(px(3.)).child(Icon::default().path(icon).with_size(px(ICON))).child(Icon::default().path("icons/chevron-up.svg").with_size(px(9.)))
}

fn so_many(n: usize) -> SharedString {
    tf(if n == 1 { phrase("{n} word") } else { phrase("{n} words") }, &[("n", &thousands(n))]).into()
}

/// Where a thing so wide begins: in the middle of `whole`, or as near to it as
/// what is taken at the left and the right leaves.
fn middle(whole: f32, wide: f32, left: f32, right: f32) -> f32 {
    ((whole - wide) / 2.).min(whole - right - wide).max(left).round()
}

/// The bottom corner of a control in a corner `round` of what the foot stands
/// in: the same curve, less the room between the two.
fn corner(round: Pixels) -> f32 {
    (f32::from(round) - ENDS).clamp(ROUND, CONTROL_H / 2.)
}

fn wide(words: &str, cx: &App) -> f32 {
    measure(words, WORDS, FontWeight::NORMAL, cx)
}

impl Viewer {
    // -- what there is to say ------------------------------------------------------

    /// Whether the file showing has a foot. One still being read keeps its
    /// room, so its sheet stands where it will.
    pub fn has_foot(&self, cx: &App) -> bool {
        let Some(pane) = &self.pane else { return false };
        let p = pane.read(cx);
        let Some(v) = p.view.as_ref() else { return false };
        match &v.body {
            FileBody::Pdf | FileBody::Picture(..) => true,
            _ if p.looks() => false,
            FileBody::Reading => !(super::tools::drawn_by_product() && file_core::files::lang_for_path(&v.path.to_string_lossy()) == "markdown"),
            // A document seen by itself (Word's Focus) has nothing round it.
            FileBody::Word => !p.word.as_ref().is_some_and(|w| w.read(cx).is_alone()),
            FileBody::Markdown(_) => !super::tools::drawn_by_product(),
            FileBody::Deck | FileBody::Grid(_) | FileBody::Code(..) | FileBody::Notebook(_) | FileBody::Html(_) => true,
            FileBody::Locked(_) | FileBody::None(_) => false,
        }
    }

    /// The page showing, of how many: none for a file with no pages, and none
    /// of any while it is not open.
    fn place(&self, cx: &mut Context<Self>) -> Option<PageAt> {
        let pane = self.pane.clone()?;
        let p = pane.read(cx);
        if let Some(word) = p.word_here() {
            return word.update(cx, |w, _| w.which_page());
        }
        if let Some(deck) = p.deck() {
            return Some(deck.read(cx).which_page());
        }
        p.reader.as_ref().map(|r| r.read(cx).which_page())
    }

    fn go_to(&self, page: usize, cx: &mut Context<Self>) {
        let Some(pane) = self.pane.clone() else { return };
        let p = pane.read(cx);
        if let Some(word) = p.word_here() {
            word.update(cx, |w, cx| w.turn_to(page - 1, cx));
        } else if let Some(deck) = p.deck().cloned() {
            deck.update(cx, |d, cx| d.go(page - 1, cx));
        } else if let Some(reader) = p.reader.clone() {
            reader.update(cx, |r, cx| r.go_page(page as i64 - 1, true, cx));
        }
    }

    fn shown(&self, cx: &mut Context<Self>) -> Option<SizeNow> {
        let pane = self.pane.clone()?;
        let p = pane.read(cx);
        if let Some(word) = p.word_here() {
            return Some(word.update(cx, |w, _| w.size_now()));
        }
        if let Some(deck) = p.deck() {
            return Some(deck.read(cx).size_now());
        }
        if let Some(reader) = &p.reader {
            return Some(reader.read(cx).size_now());
        }
        if let Some(grid) = p.grid() {
            return Some(grid.read(cx).size_now());
        }
        let own = |percent: f32| SizeNow { fit: Fit::At(percent), percent, fits: None, wide: false, whole: None };
        if let Some(size) = p.page_shown() {
            return Some(own(size));
        }
        p.sizes_words().then(|| own(p.larger()))
    }

    fn resize(&self, to: Fit, cx: &mut Context<Self>) {
        let Some(pane) = self.pane.clone() else { return };
        let p = pane.read(cx);
        if let Some(word) = p.word_here() {
            word.update(cx, |w, cx| w.zoom_to(to, None, cx));
        } else if let Some(deck) = p.deck().cloned() {
            deck.update(cx, |d, cx| d.zoom_to(to, None, cx));
        } else if let Some(reader) = p.reader.clone() {
            reader.update(cx, |r, cx| r.set_size(to, cx));
        } else if let Some(grid) = p.grid().cloned() {
            grid.update(cx, |s, cx| match to {
                Fit::At(to) => s.zoom_to(to, None, cx),
                _ => s.zoom_to(1., None, cx),
            });
        } else if let Fit::At(to) = to {
            pane.update(cx, |p, cx| p.page_to(to, cx));
        }
        cx.notify();
    }

    /// The words of the file, or of what is chosen in it. A text's are counted
    /// a moment after the typing, and said as they were until then.
    fn words_here(&mut self, cx: &mut Context<Self>) -> Option<SharedString> {
        let pane = self.pane.clone()?;
        let p = pane.read(cx);
        if let Some(word) = p.word_here() {
            let (said, due) = word.read(cx).words_said();
            if due && self.foot.tally.again.is_none() {
                self.foot.tally.again = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(crate::word::CHOSEN_REST).await;
                    let _ = this.update(cx, |this, cx| {
                        this.foot.tally.again = None;
                        cx.notify();
                    });
                }));
            }
            return Some(said.into());
        }
        if let Some(deck) = p.deck().map(|d| d.read(cx)).filter(|d| d.which_page().all > 0) {
            return Some(so_many(deck.words_said()));
        }
        // A PDF is counted anew where it is another file than it was.
        let pdf = p.reader.as_ref().and_then(|r| r.read(cx).to_count());
        if pdf.is_none() && !p.has_words() && !p.reads_words() {
            return None;
        }
        let of = (pane.entity_id(), pdf.as_ref().map_or_else(|| p.typed(), |doc| Arc::as_ptr(doc) as usize as u64));
        if self.foot.tally.of != Some(of) {
            let first = self.foot.tally.of.is_none_or(|(id, _)| id != of.0);
            if first {
                self.foot.tally.words = None;
            }
            self.foot.tally.of = Some(of);
            self.foot.tally.counting = Some(cx.spawn(async move |this, cx| {
                if !first {
                    cx.background_executor().timer(COUNT_AFTER).await;
                }
                // Taken once the typing rests: a long text copied at every key
                // was most of what this cost.
                let n = match pdf {
                    // Every page of it is read, so what is looked at goes first.
                    Some(doc) => {
                        cx.background_executor().timer(PDF_AFTER).await;
                        let had = Arc::downgrade(&doc);
                        cx.background_executor().spawn_with_priority(gpui::Priority::Low, async move {
                            drop(doc);
                            crate::reader::count_words(&had)
                        }).await
                    }
                    None => {
                        let Ok(Some(text)) = this.update(cx, |this, cx| this.pane.as_ref().filter(|p| p.entity_id() == of.0).and_then(|p| p.read(cx).to_count(cx))) else { return };
                        Some(cx.background_executor().spawn(async move { wordcraft_doc::count_words(&text()) }).await)
                    }
                };
                let _ = this.update(cx, |this, cx| {
                    this.foot.tally.words = n;
                    cx.notify();
                });
            }));
        }
        self.foot.tally.words.map(so_many)
    }

    /// The language the words are checked in, and whether they are: the
    /// document's own for one that says it of its words, else the settings'.
    /// None for a file with nothing to check.
    fn language(&self, cx: &App) -> Option<(SharedString, bool)> {
        let p = self.pane.as_ref()?.read(cx);
        let asked = crate::proof::language(cx);
        let named = crate::proof::name_of;
        let off = || (SharedString::from(t("Not Checked")), false);
        if let Some(own) = p.word_here().map(|w| w.read(cx).tagged()).or_else(|| p.deck().map(|d| d.read(cx).tagged())) {
            let Some(asked) = asked.filter(|_| own.as_deref() != Some("off")) else { return Some(off()) };
            let Some(tag) = own else { return Some((named(asked), true)) };
            let name = crate::proof::TAGS.iter().find(|(key, _)| *key == tag).map_or_else(|| crate::proof::spoken(Some(&tag), asked).map_or_else(|| tag.clone().into(), named), |(_, name)| t(name).into());
            return Some((name, crate::proof::spoken(Some(&tag), asked).is_some()));
        }
        let (asked, told) = match p.grid().map(|g| g.read(cx)) {
            Some(grid) => (grid.checked_in(), grid.told_in()),
            None => (p.speaks(cx), p.told()),
        };
        // Told from its words, it says what they were found to be in: one there is
        // no check of by its name all the same.
        let said = |key: &str| match told.filter(|_| crate::proof::is_auto(key)) {
            Some(told) => (named(&told.tag), told.check.is_some()),
            None => (named(key), true),
        };
        (p.grid().is_some() || p.has_words()).then(|| asked.map_or_else(off, said))
    }

    /// The parts of the file that are out or away, and its show.
    fn presses(&self, cx: &App) -> Vec<Press> {
        self.pane.as_ref().and_then(|p| p.read(cx).deck()).map(|d| d.read(cx).foot_presses()).unwrap_or_default()
    }

    fn pressed(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(deck) = self.pane.as_ref().and_then(|p| p.read(cx).deck().cloned()) else { return };
        let under = self.foot.at.borrow().get(id).copied();
        deck.update(cx, |d, cx| d.foot_press(id, under, window, cx));
        cx.notify();
    }

    // -- the bar -------------------------------------------------------------------

    /// The bar, `whole` wide.
    pub(super) fn render_foot(&mut self, whole: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.has_foot(cx) {
            self.foot.field = None;
            return None;
        }
        let theme = crate::look::on_chrome(cx.theme());
        let room = whole - 2. * ENDS;
        // A file that is not open has no page to be on, and is of no size.
        let at = self.place(cx);
        let open = at.is_none_or(|at| at.all > 0);
        let shown = self.shown(cx).filter(|_| open);
        let language = self.language(cx).filter(|_| open);
        let grid = self.pane.as_ref().and_then(|p| p.read(cx).grid().cloned());
        let parts = if open { self.presses(cx) } else { Vec::new() };
        let corners = crate::page().corners;
        self.foot.ends = (corner(corners.bottom_left), corner(corners.bottom_right));
        let ends = self.foot.ends;
        let written = self.written_said(cx);
        let disk = self.disk_wide(APART, cx);
        let is = |on: bool| if on { 1. } else { 0. };
        // How wide the right end is, each thing with the gap before it.
        let right_w = |f: &Form, cx: &App| {
            let named: f32 = parts.iter().map(|p| language_w(t(p.words), is(f.names), cx) + APART).sum();
            let coded = written.as_ref().map_or(0., |(_, wide)| if f.names { *wide } else { BUTTON } + APART);
            named + coded + if f.names { disk.0 } else { disk.1 } + shown.map_or(0., |s| APART + how_w(&s, is(f.size), cx) + 2. * BUTTON * is(f.steps))
        };
        let (left, counted, form) = if let Some(grid) = grid {
            let told = language.is_some();
            let beside = |f: &Form, cx: &App| right_w(f, cx) + if told { BUTTON + APART } else { 0. };
            // Its sheets are gone through once a frame: a workbook has hundreds.
            let sheets = grid.read(cx).sheets(cx);
            let form = BOOKS.into_iter().find(|f| beside(f, cx) + grid.read(cx).foot_w(f, &sheets, room, cx) <= room).unwrap_or(BOOKS[BOOKS.len() - 1]);
            let inside = (room - beside(&form, cx)).max(0.);
            (div().flex_shrink_0().w(px(inside)).child(grid.update(cx, |s, cx| s.foot(&form, sheets, inside, ends.0, cx))).into_any_element(), None, form)
        } else {
            let place = at.filter(|_| open).map(|at| self.place_piece(at, cx)).or_else(|| self.line_piece(cx));
            let words = self.words_here(cx);
            let note = self.pane.as_ref().and_then(|p| p.read(cx).deck()).and_then(|d| d.read(cx).foot_note());
            let took = |f: &Form| {
                let count = words.as_ref().map_or(0., |said| if f.count { wide(said, cx) + 2. * PAD } else { BUTTON } + APART);
                let told = language.as_ref().map_or(0., |(name, _)| language_w(name, is(f.names), cx) + APART);
                let note = note.map_or(0., |(_, said)| language_w(t(said), is(f.names), cx) + APART);
                place.as_ref().map_or(0., |p| p.wide + APART) + count + told + note + right_w(f, cx) + 4.
            };
            let form = TEXTS.into_iter().find(|f| took(f) <= room).unwrap_or(TEXTS[TEXTS.len() - 1]);
            let (names, count) = (chosen("foot:names", form.names), chosen("foot:count", form.count));
            let mut left: Vec<Piece> = place.into_iter().collect();
            let words = words.map(|said| self.words_piece(said, count, cx));
            left.extend(language.clone().map(|(words, on)| self.language_piece(words, on, names, cx)));
            left.extend(note.map(|(icon, said)| self.note_piece(icon, said, names, cx)));
            // The count stands in the window's middle, where it is in every kind
            // of file, or as near to it as what is beside it leaves.
            let before = left.iter().map(|p| p.wide + APART).sum::<f32>();
            let counted = words.map(|p| {
                let at = middle(whole, p.wide, ENDS + before, right_w(&form, cx) + ENDS);
                div().absolute().top(px((FOOT_H - 1. - CONTROL_H) / 2.)).left(px(at)).child(p.el)
            });
            let left = left.into_iter().enumerate().map(|(n, p)| if n == 0 { p.el.rounded_bl(px(ends.0)) } else { p.el });
            (h_flex().min_w_0().gap(px(APART)).children(left).into_any_element(), counted, form)
        };
        self.foot.form = Some(form);
        let books = self.pane.as_ref().is_some_and(|p| p.read(cx).grid().is_some());
        let (names, steps, size) = (chosen("foot:names", form.names), chosen("foot:steps", form.steps), chosen("foot:size", form.size));
        let coded = written.and_then(|(said, wide)| {
            let pane = self.pane.clone()?;
            Some(self.render_written(&pane, said, BUTTON + (wide - BUTTON) * names, names, cx))
        });
        let said = language.filter(|_| books).map(|(words, on)| self.language_piece(words, on, 0., cx).el);
        let parts: Vec<_> = parts.into_iter().map(|p| self.part_piece(p, names, cx)).collect();
        let zoom = shown.map(|s| self.zoom_piece(&s, steps, size, cx));
        let right = h_flex().flex_shrink_0().gap(px(APART)).children(self.disk_piece(names, cx)).children(said).children(parts).children(coded).children(zoom);
        Some(
            h_flex()
                .id("foot")
                .relative()
                .w_full()
                .h(px(FOOT_H))
                .flex_shrink_0()
                .px(px(ENDS))
                .gap(px(APART))
                .items_center()
                .justify_between()
                .bg(crate::look::layers(&theme).chrome)
                .rounded_bl(corners.bottom_left)
                .rounded_br(corners.bottom_right)
                .border_t_1()
                .border_color(theme.border)
                .text_size(px(WORDS))
                .text_color(theme.muted_foreground)
                // A press beside its controls leaves the keyboard with the file.
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation()
                })
                .child(left)
                .children(counted)
                .child(right)
                .into_any_element(),
        )
    }

    /// The page showing, in a box its number is typed in, and how many there
    /// are. The whole of it takes the press.
    fn place_piece(&self, at: PageAt, cx: &mut Context<Self>) -> Piece {
        let theme = crate::look::on_chrome(cx.theme());
        let digits = measure(&"0".repeat(at.all.to_string().len()), WORDS, FontWeight::NORMAL, cx);
        let of = format!("/ {}", at.all);
        // As much room round the number as the control has round the other: the
        // caret is in it when the number is written, and nothing moves.
        let (boxed, rest) = (digits + 2. * BOX, wide(&of, cx) + BOX);
        let inside = match &self.foot.field {
            Some((field, _)) => Input::new(field).in_place().text_center().into_any_element(),
            None => div().w_full().text_center().child(at.here.to_string()).into_any_element(),
        };
        let typing = self.foot.field.is_some();
        let words = SharedString::from(crate::shortcuts::keyed(t("Go to Page"), "pdf-go"));
        let el = control("foot-page", !typing, &theme)
            .pl(px(1.))
            .pr(px(PAD))
            .cursor_text()
            .when(!typing, |d| d.managed_tooltip(move |window, cx| tip(words.clone(), window, cx)))
            .child(
                div()
                    .w(px(boxed))
                    .h(px(CONTROL_H - 2.))
                    .px(px(BOX - CARET))
                    .line_height(px(CONTROL_H - 2.))
                    .flex()
                    .items_center()
                    .rounded(px(ROUND - 1.))
                    .rounded_bl(px(self.foot.ends.0 - 1.))
                    .bg(theme.foreground.opacity(if typing { 0.1 } else { 0.05 }))
                    .text_color(theme.foreground)
                    .child(inside),
            )
            .child(div().pl(px(BOX)).child(of))
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.page_typed(false, window, cx)))
            .on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                if this.foot.field.is_none() {
                    this.ask_page(window, cx);
                }
            }));
        Piece { wide: boxed + rest + 1. + PAD, el }
    }

    /// The keyboard in the page's box, or back in the file where it is there.
    pub(crate) fn ask_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.foot.field.is_some() {
            return self.page_typed(false, window, cx);
        }
        let Some(at) = self.place(cx).filter(|at| at.all > 0) else { return };
        let field = cx.new(|cx| InputState::new(window, cx));
        field.update(cx, |s, cx| {
            s.set_value(at.here.to_string(), window, cx);
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        let sub = cx.subscribe_in(&field, window, |this, _, e: &InputEvent, window, cx| match e {
            InputEvent::PressEnter { .. } => this.page_typed(true, window, cx),
            InputEvent::Blur => {
                this.foot.field = None;
                cx.notify();
            }
            _ => {}
        });
        self.foot.field = Some((field, sub));
        cx.notify();
    }

    /// The box is done with: to the page typed in it, or not.
    fn page_typed(&mut self, go: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((field, _)) = self.foot.field.take() else { return };
        let asked = field.read(cx).value().trim().parse::<usize>().ok().filter(|_| go);
        if let (Some(page), Some(at)) = (asked, self.place(cx)) {
            self.go_to(page.clamp(1, at.all.max(1)), cx);
        }
        if let Some(pane) = &self.pane {
            pane.update(cx, |p, cx| {
                p.focus_due = true;
                cx.notify();
            });
        }
        window.refresh();
        cx.notify();
    }

    /// Another file shows: a page asked of the last one is not this one's.
    pub(super) fn foot_of_another(&mut self) {
        self.foot.field = None;
    }

    /// Whether a page's number is being typed.
    pub(super) fn asks_page(&self) -> bool {
        self.foot.field.is_some()
    }

    pub(super) fn ask_page_no_more(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.page_typed(false, window, cx);
    }

    /// The caret's line and column in a text as it is written. A press asks for
    /// another line.
    fn line_piece(&self, cx: &mut Context<Self>) -> Option<Piece> {
        let pane = self.pane.clone()?;
        let (line, column) = pane.read(cx).caret_at(cx)?;
        let theme = crate::look::on_chrome(cx.theme());
        // With several carets, how many: no one line is theirs.
        let many = pane.read(cx).carets_here(cx);
        let said = if many > 1 { tf("{n} cursors", &[("n", &thousands(many))]) } else { tf("Ln {line}, Col {column}", &[("line", &thousands(line)), ("column", &thousands(column))]) };
        // As wide as the longest it grows to in a while, so what is after it
        // stands still as the caret goes.
        let room = tf("Ln {line}, Col {column}", &[("line", &thousands(line.max(10))), ("column", &"00")]);
        let wide = wide(&room, cx).max(wide(&said, cx)) + 2. * PAD;
        let words = SharedString::from(crate::shortcuts::keyed(t("Go to Line"), "go-to-line"));
        let el = control("foot-line", true, &theme)
            .w(px(wide))
            .px(px(PAD))
            .managed_tooltip(move |window, cx| tip(words.clone(), window, cx))
            .child(said)
            .on_click(move |_, window, cx| {
                swallow_click(window, cx);
                pane.update(cx, |p, cx| p.line_turn(window, cx));
            });
        Some(Piece { wide, el })
    }

    /// How many words, `share` of the way from a sign to the words. A Word
    /// document's drops the rest of what is counted, and a sign what it stands for.
    fn words_piece(&self, said: SharedString, share: f32, cx: &mut Context<Self>) -> Piece {
        let theme = crate::look::on_chrome(cx.theme());
        let word = self.pane.as_ref().and_then(|p| p.read(cx).word_here());
        let at = self.foot.at.clone();
        let wide = BUTTON + (wide(&said, cx) + 2. * PAD - BUTTON) * share;
        let (live, hint, note) = (word.is_some() || share < 1., said.clone(), said.clone());
        let el = control("foot-words", live, &theme)
            .w(px(wide))
            .justify_center()
            .overflow_hidden()
            .child(anchor(&at, "foot-words"))
            .when(share > 0.5, |d| d.child(div().opacity(2. * share - 1.).child(said)))
            .when(share <= 0.5, |d| d.child(div().opacity(1. - 2. * share).child(Icon::default().path("icons/hash.svg").with_size(px(ICON)))))
            .when(share > 0. && share < 1., |d| d.child(next_frame()))
            .when(share <= 0., |d| d.managed_tooltip(move |window, cx| tip(hint.clone(), window, cx)))
            .when(live, |d| {
                d.on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    let Some(under) = at.borrow().get("foot-words").copied() else { return };
                    match &word {
                        Some(word) => word.update(cx, |w, cx| w.count_under(under, cx)),
                        None => this.menus.show_under(SAID, under, vec![Entry::Note(note.clone())]),
                    }
                    cx.notify();
                }))
            });
        Piece { wide, el }
    }

    /// What there is to know of the file or of its slide: a sign, and its words
    /// beside it or dropped from it.
    fn note_piece(&self, icon: &'static str, said: &'static str, share: f32, cx: &mut Context<Self>) -> Piece {
        let (theme, name, at) = (crate::look::on_chrome(cx.theme()), SharedString::from(t(said)), self.foot.at.clone());
        let (wide, hint, note) = (language_w(&name, share, cx), name.clone(), name.clone());
        let el = control(SAID, share < 1., &theme)
            .w(px(wide))
            .overflow_hidden()
            .pl(px((BUTTON - ICON) / 2.))
            .gap(px(5.))
            .child(anchor(&at, SAID))
            .child(Icon::default().path(icon).with_size(px(ICON)))
            .when(share > 0., |d| d.child(div().opacity(share).child(name)))
            .when(share > 0. && share < 1., |d| d.child(next_frame()))
            .when(share <= 0., |d| d.managed_tooltip(move |window, cx| tip(hint.clone(), window, cx)))
            .when(share < 1., |d| {
                d.on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    let Some(under) = at.borrow().get(SAID).copied() else { return };
                    this.menus.show_under(SAID, under, vec![Entry::Note(note.clone())]);
                    cx.notify();
                }))
            });
        Piece { wide, el }
    }

    /// A part of the file that is out or away, lit while it is out: PowerPoint's
    /// own button for the notes never says which.
    fn part_piece(&self, p: Press, share: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let (theme, name) = (crate::look::on_chrome(cx.theme()), SharedString::from(t(p.words)));
        let hint = name.clone();
        self.held(p, &theme, cx)
            .w(px(language_w(&name, share, cx)))
            .overflow_hidden()
            .pl(px((BUTTON - ICON) / 2.))
            .gap(px(5.))
            .child(Icon::default().path(p.icon).with_size(px(ICON)))
            .when(share > 0., |d| d.child(div().opacity(share).child(name)))
            .when(share > 0. && share < 1., |d| d.child(next_frame()))
            .when(share <= 0., |d| d.managed_tooltip(move |window, cx| tip(hint.clone(), window, cx)))
    }

    /// A control that stays lit while what it is for is so.
    fn held(&self, p: Press, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = chosen(p.id, p.on);
        control(p.id, false, theme)
            .cursor_pointer()
            .lights_or(p.id, p.on, theme.foreground.opacity(0.07), theme.primary.opacity(0.14))
            .text_color(crate::widgets::mix(theme.muted_foreground, theme.primary, on))
            .child(anchor(&self.foot.at, p.id))
            .on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                this.pressed(p.id, window, cx);
            }))
    }

    /// The language the words are checked in, `share` of the way from its icon
    /// to its name with it.
    fn language_piece(&self, name: SharedString, on: bool, share: f32, cx: &mut Context<Self>) -> Piece {
        let theme = crate::look::on_chrome(cx.theme());
        let wide = language_w(&name, share, cx);
        let ink = if on { theme.muted_foreground } else { theme.muted_foreground.opacity(0.6) };
        let hint = SharedString::from(if on { format!("{} · {name}", t("Spelling and Grammar")) } else { format!("{} · {}", t("Spelling and Grammar"), t("Not Checked")) });
        let el = control(LANGUAGE, true, &theme)
            .w(px(wide))
            .overflow_hidden()
            .text_color(ink)
            .pl(px((BUTTON - ICON) / 2.))
            .gap(px(5.))
            .child(anchor(&self.foot.at, LANGUAGE))
            .child(Icon::default().path(if on { "icons/text-spellcheck.svg" } else { "icons/text-spellcheck-off.svg" }).with_size(px(ICON)))
            .when(share > 0., |d| d.child(div().opacity(share).child(name)))
            .when(share > 0. && share < 1., |d| d.child(next_frame()))
            .when(share < 1., |d| d.managed_tooltip(move |window, cx| tip(hint.clone(), window, cx)))
            .on_click(cx.listener(|this, _, window, cx| {
                swallow_click(window, cx);
                this.drop_language(cx);
            }));
        Piece { wide, el }
    }

    fn drop_language(&mut self, cx: &mut Context<Self>) {
        let Some(under) = self.foot.at.borrow().get(LANGUAGE).copied() else { return };
        let Some(pane) = self.pane.clone() else { return };
        let p = pane.read(cx);
        let (on, told) = match p.grid().map(|g| g.read(cx)) {
            Some(grid) => (grid.checked_in(), grid.told_in().cloned()),
            None if p.has_words() => (p.speaks(cx), p.told().cloned()),
            None => (crate::proof::language(cx), None),
        };
        let own = p.word_here().map(|w| w.read(cx).tagged()).or_else(|| p.deck().map(|d| d.read(cx).tagged()));
        let row = |id: String, icon: &'static str, label: SharedString, chosen: bool| Entry::Choice { id: id.into(), icon, label, picture: false, chosen };
        let mut rows = vec![row("check".into(), "icons/text-spellcheck.svg", t("Check Spelling and Grammar").into(), on.is_some()), Entry::Rule];
        match own {
            Some(tag) => {
                let now = tag.or_else(|| on.map(str::to_string));
                rows.extend(crate::proof::TAGS.iter().map(|(key, name)| row(format!("tag:{key}"), "icons/language.svg", t(name).into(), now.as_deref() == Some(*key))));
            }
            None => rows.extend(file_core::check::choices().map(|(key, name)| {
                // Automatic says what it found, where that is what is on.
                let found = told.as_ref().filter(|_| crate::proof::is_auto(key) && on == Some(key));
                let label = found.map_or_else(|| t(name).to_string(), |told| format!("{} · {}", t(name), crate::proof::name_of(&told.tag)));
                row(format!("in:{key}"), "icons/language.svg", label.into(), on == Some(key))
            })),
        }
        rows.extend([Entry::Rule, Entry::Keyed { id: "spell".into(), icon: "icons/list-details.svg", label: t("Check Document…").into(), keys: "F7".into() }]);
        self.menus.show_under(LANGUAGE, under, rows);
        cx.notify();
    }

    fn language_pick(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let on = crate::proof::language(cx).is_some();
        let Some(pane) = self.pane.clone() else { return };
        // A table's marks are asked for apart from a text's.
        if pane.read(cx).grid().is_some() {
            let own = crate::proof::language_of_tables().is_some();
            // Whether tables are marked is one value for all of them.
            let mark = |on: bool, cx: &mut Context<Self>| {
                crate::on(|k| k.tables_checked = on.then(|| file_core::check::AUTO.0.into()));
                for pane in crate::pane::all(cx) {
                    pane.update(cx, |_, cx| cx.notify());
                }
            };
            match id.split_once(':') {
                Some(("in", key)) => {
                    if let Some(grid) = pane.read(cx).grid().cloned() {
                        grid.update(cx, |g, cx| g.speak(file_core::check::choice(key), cx));
                    }
                    if !own {
                        mark(true, cx);
                    }
                }
                None if id == "check" => mark(!own, cx),
                _ => pane.update(cx, |p, cx| {
                    p.focus_due = true;
                    p.check_spelling(window, cx)
                }),
            }
            cx.notify();
            return;
        }
        match id.split_once(':') {
            // This file's alone, kept with its place.
            Some(("in", key)) => {
                pane.update(cx, |p, cx| p.speak(file_core::check::choice(key), cx));
                if !on {
                    cx.emit(ViewerEvent::Writing { check: true });
                }
            }
            Some((_, tag)) => {
                let p = pane.read(cx);
                if let Some(word) = p.word_here() {
                    word.update(cx, |w, cx| w.tag(tag, cx));
                } else if let Some(deck) = p.deck().cloned() {
                    deck.update(cx, |d, cx| d.tag(tag, cx));
                }
                if !on {
                    cx.emit(ViewerEvent::Writing { check: true });
                }
            }
            None if id == "check" => cx.emit(ViewerEvent::Writing { check: !on }),
            None => pane.update(cx, |p, cx| {
                p.focus_due = true;
                p.check_spelling(window, cx)
            }),
        }
    }

    /// Smaller, how large, larger: a press on the middle one drops the sizes
    /// there are, or has a text's words as they were. By itself it has the
    /// other two in what it drops.
    fn zoom_piece(&self, shown: &SizeNow, steps: f32, named: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = crate::look::on_chrome(cx.theme());
        let step = |id: &'static str, icon: &'static str, words: &'static str, key: &'static str, closer: bool, cx: &mut Context<Self>| {
            let el = button(id, icon, crate::shortcuts::keyed(t(words), key), &theme).on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                this.zoom(Some(closer), cx);
            }));
            part(steps, Piece { wide: BUTTON, el: if closer { el.rounded_br(px(self.foot.ends.1)) } else { el } })
        };
        let words = if named > 0.5 { shown.said() } else { crate::size::said(shown.percent) };
        let texts = steps >= 1. && self.pane.as_ref().is_some_and(|p| !p.read(cx).zooms());
        let hint = match (texts, shown.fit) {
            (true, _) => Some(crate::shortcuts::keyed(t("Reset Zoom"), "zoom-reset")),
            _ if named <= 0.5 => Some(shown.said()).filter(|said| *said != words),
            (_, Fit::At(_)) => None,
            _ => Some(crate::size::said(shown.percent)),
        };
        let how = control(ZOOM, true, &theme)
            .w(px(how_w(shown, named, cx)))
            .when(steps <= 0., |d| d.rounded_br(px(self.foot.ends.1)))
            .justify_center()
            .text_color(theme.foreground)
            .child(anchor(&self.foot.at, ZOOM))
            .child(words)
            .when_some(hint, |d, hint| d.managed_tooltip(move |window, cx| tip(hint.clone(), window, cx)))
            .on_click(cx.listener(move |this, _, window, cx| {
                swallow_click(window, cx);
                if texts { this.zoom(None, cx) } else { this.drop_zoom(cx) }
            }));
        let out = step("foot-zoom-out", "icons/minus.svg", "Zoom Out", "zoom-out", false, cx);
        let closer = step("foot-zoom-in", "icons/plus.svg", "Zoom In", "zoom-in", true, cx);
        h_flex().flex_shrink_0().children(out).child(how).children(closer).into_any_element()
    }

    fn drop_zoom(&mut self, cx: &mut Context<Self>) {
        let (Some(under), Some(shown)) = (self.foot.at.borrow().get(ZOOM).copied(), self.shown(cx)) else { return };
        let row = |id: String, icon: &'static str, label: SharedString, chosen: bool| Entry::Choice { id: id.into(), icon, label, picture: false, chosen };
        let keyed = |id: &'static str, icon: &'static str, words: &'static str, key: &str| Entry::Keyed { id: id.into(), icon, label: t(words).into(), keys: crate::shortcuts::signs(key).into() };
        let mut rows = Vec::new();
        if self.foot.form.is_some_and(|f| !f.steps) {
            rows.extend([keyed("in", "icons/plus.svg", "Zoom In", "zoom-in"), keyed("out", "icons/minus.svg", "Zoom Out", "zoom-out")]);
            if self.pane.as_ref().is_some_and(|p| !p.read(cx).zooms()) {
                rows.push(keyed("again", "icons/zoom-reset.svg", "Reset Zoom", "zoom-reset"));
                self.menus.show_under(ZOOM, under, rows);
                return cx.notify();
            }
            rows.push(Entry::Rule);
        }
        let before = rows.len();
        if let Some(name) = shown.fits {
            rows.push(row("page".into(), "icons/focus-2.svg", t(name).into(), shown.fit == Fit::Page));
        }
        if shown.wide {
            rows.push(row("width".into(), "icons/width-wide.svg", t("Fit Width").into(), shown.fit == Fit::Width));
        }
        if let Some(whole) = shown.whole {
            rows.push(row("whole".into(), "icons/file.svg", t(whole).into(), shown.fit == Fit::Whole));
        }
        if rows.len() > before {
            rows.push(Entry::Rule);
        }
        let now = (shown.percent * 100.).round() as u16;
        rows.extend(SIZES.map(|z| row(format!("{z}"), "icons/search.svg", format!("{z}%").into(), shown.fit.by_hand() && now == z)));
        self.menus.show_under(ZOOM, under, rows);
        cx.notify();
    }

    /// A choice of a menu of the foot's.
    pub(super) fn foot_pick(&mut self, what: &str, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if what == LANGUAGE {
            return self.language_pick(id, window, cx);
        }
        let to = match id {
            "in" | "out" => return self.zoom(Some(id == "in"), cx),
            "again" => return self.zoom(None, cx),
            "page" => Fit::Page,
            "width" => Fit::Width,
            "whole" => Fit::Whole,
            z => match z.parse::<f32>() {
                Ok(z) => Fit::At(z / 100.),
                Err(_) => return,
            },
        };
        self.resize(to, cx);
    }
}

/// How wide the middle of the zoom is, one width whatever it says: with room
/// for the names of its sizes, or for a percent alone.
fn how_w(shown: &SizeNow, named: f32, cx: &App) -> f32 {
    let bare = wide("400%", cx);
    let names = shown.fits.into_iter().chain(shown.whole).chain(shown.wide.then_some("Fit Width"));
    let full = names.map(|w| wide(t(w), cx)).fold(bare, f32::max);
    bare + (full - bare) * named + 2. * PAD
}

fn language_w(name: &str, share: f32, cx: &App) -> f32 {
    BUTTON + (wide(name, cx) + 5. - (BUTTON - ICON) / 2. + PAD) * share
}

#[cfg(test)]
mod tests {
    use super::{middle, Form, BOOKS, TEXTS};
    use crate::proof::TAGS;
    use core::prelude::v1::test;

    #[test]
    fn what_gives_way_goes_one_after_another() {
        let kept = |f: &Form| [f.names, f.steps, f.count, f.size, f.tabs].into_iter().filter(|on| *on).count() + f.figures as usize;
        for all in [&TEXTS[..], &BOOKS[..]] {
            assert!(all.windows(2).all(|w| kept(&w[0]) == kept(&w[1]) + 1));
        }
    }

    #[test]
    fn the_count_is_in_the_middle_while_there_is_room() {
        assert_eq!((middle(900., 80., 200., 150.), middle(400., 80., 200., 60.), middle(400., 80., 100., 170.)), (410., 200., 150.));
    }

    #[test]
    fn a_control_in_a_corner_has_the_corners_own_curve() {
        assert_eq!((super::corner(gpui::px(12.)), super::corner(gpui::px(0.)), super::corner(gpui::px(40.))), (7., super::ROUND, super::CONTROL_H / 2.));
    }

    #[test]
    fn a_language_the_check_has_is_among_those_offered() {
        for (key, _) in file_core::check::LANGUAGES {
            assert!(TAGS.iter().any(|(tag, _)| tag.starts_with(&key[..2])), "{key}");
        }
    }
}
