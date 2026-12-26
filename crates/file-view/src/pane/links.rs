//! Links by name: one followed, and what one may lead to offered as it is
//! typed (`[[`), in a card under the caret, in a text as it reads and as it is
//! written. The keyboard stays in the text: ↑ and ↓ go along the card, ↩ and ⇥
//! take what is lit, Escape puts it away, and anything else is typed.

use file_core::notes::{self, Offer};
use gpui_component::input;

use super::doc::notebook;
use super::*;
use crate::live;
use crate::widgets::{hover_layer, Lights as _};

/// The card of what a link may lead to.
#[derive(Default)]
pub(crate) struct Offers {
    /// What was typed after the brackets, by its bytes in the text, and whether
    /// it is a frame's, and the brackets that close it already.
    typed: Option<Typed>,
    list: Vec<Offer>,
    lit: usize,
    /// Which asking the list answers.
    turn: u64,
    /// Put away by hand: it stays away until the brackets are left.
    away: Option<usize>,
    born: Option<std::time::Instant>,
    rows: ScrollHandle,
}

#[derive(Clone, PartialEq, Debug)]
struct Typed {
    at: std::ops::Range<usize>,
    words: String,
    frame: bool,
    closed: usize,
}

const ROW: f32 = 28.;
const WIDE: f32 = 300.;
/// How many rows show at once.
const ROWS: usize = 8;

impl Pane {
    /// `[[inside]]` followed from this file.
    pub(crate) fn open_named(&mut self, inside: &str, cx: &mut Context<Self>) {
        self.open_named_from(inside, self.path.clone(), cx)
    }

    /// The same, from another file: a note in a frame.
    pub(crate) fn open_named_from(&mut self, inside: &str, from: PathBuf, cx: &mut Context<Self>) {
        let n = notes::named(inside);
        let (name, part) = (n.file.to_string(), n.part.unwrap_or("").to_string());
        if name.is_empty() {
            if from == self.path {
                self.part_due = (!part.is_empty()).then(|| (part, std::time::Instant::now()));
                cx.notify();
            } else {
                heads::go_once_open(&from, part);
                cx.emit(PaneEvent::Open(from));
            }
            return;
        }
        let all = crate::notes();
        let (makes, asked) = (all.makes(), name.clone());
        let finding = cx.background_executor().spawn({
            let from = from.clone();
            async move { all.find(&from, &asked) }
        });
        cx.spawn(async move |this, cx| {
            let found = finding.await;
            let _ = this.update(cx, |_, cx| match found {
                Some(found) => {
                    heads::go_once_open(&found, part);
                    cx.emit(PaneEvent::Open(found));
                }
                None if makes => crate::ask_host(crate::Asked::Make { from, name }, cx),
                None => cx.emit(PaneEvent::Bad(tf("There is no file at {path}", &[("path", &name)]))),
            });
        })
        .detach();
    }

    // -- as it is typed ---------------------------------------------------------

    /// The text and the caret in it, whichever way the file shows, where it is
    /// written in now.
    fn typing(&self, window: &Window, cx: &App) -> Option<(String, usize, usize)> {
        if notebook(&self.path) || written_as(&self.path).is_some() || !matches!(self.view.as_ref()?.body, FileBody::Markdown(_)) {
            return None;
        }
        if let Some(editor) = self.canvas() {
            let e = editor.read(cx);
            if !e.keyboard().is_focused(window) || e.has_selection() || e.composing() {
                return None;
            }
            let (line, col) = e.caret_place();
            return Some((e.line_text(line)?.to_string(), col, e.line_bytes(line).start));
        }
        let state = self.editor.as_ref().filter(|ed| self.by_raw() && ed.saved.is_some())?.state.read(cx);
        let sel = state.selected_range();
        if !gpui::Focusable::focus_handle(state, cx).is_focused(window) || !sel.is_empty() {
            return None;
        }
        let text = state.text();
        let ix = text.byte_to_line_idx(sel.start, ropey::LineType::LF);
        let start = text.line_to_byte_idx(ix, ropey::LineType::LF);
        let line = text.line(ix, ropey::LineType::LF).to_string();
        Some((line.trim_end_matches(['\n', '\r']).to_string(), sel.start - start, start))
    }

    /// What is being typed looked at, after a change or a move: the card asked
    /// for, or put away.
    pub(crate) fn offers_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.typing(window, cx).and_then(|(line, col, start)| {
            let (r, frame, closed) = notes::typed(&line, col)?;
            Some(Typed { words: line[r.clone()].to_string(), at: start + r.start..start + r.end, frame, closed })
        });
        let o = &mut self.offers;
        if typed == o.typed {
            return;
        }
        let Some(now) = typed else {
            let shown = o.typed.take().is_some();
            (o.away, o.born) = (None, None);
            o.list.clear();
            o.turn += 1;
            if shown {
                cx.notify();
            }
            return;
        };
        // One come to by moving into a link that is written already says
        // nothing until it is typed in.
        let begun = o.typed.as_ref().is_some_and(|was| was.at.start == now.at.start);
        if !begun && now.closed == 2 && !now.words.is_empty() {
            o.away = Some(now.at.start);
        }
        o.typed = Some(now.clone());
        o.turn += 1;
        if o.away.is_some_and(|at| at != now.at.start) {
            o.away = None;
        }
        if o.away.is_some() {
            return;
        }
        let (turn, all, from) = (o.turn, crate::notes(), self.path.clone());
        // A heading of the note itself is in what is typed here, not on the disk.
        let own = self.canvas().map(|e| e.read(cx).text()).or_else(|| self.editor.as_ref().map(|ed| ed.state.read(cx).text().to_string()));
        let asking = cx.background_executor().spawn(async move {
            match now.words.split_once('#') {
                Some((file, part)) => {
                    let text = if file.trim().is_empty() { own } else { all.find(&from, file.trim()).filter(|f| all.at_hand(f)).and_then(|f| std::fs::read_to_string(f).ok()) };
                    notes::parts_offered(file, &text.unwrap_or_default(), part)
                }
                None => all.offers(&from, &now.words, now.frame),
            }
        });
        cx.spawn(async move |this, cx| {
            let list = asking.await;
            let _ = this.update(cx, |this, cx| {
                let o = &mut this.offers;
                if o.turn != turn {
                    return;
                }
                if o.list != list {
                    o.lit = 0;
                    o.rows.set_offset(point(px(0.), px(0.)));
                }
                o.list = list;
                if o.list.is_empty() {
                    o.born = None;
                } else {
                    o.born.get_or_insert_with(std::time::Instant::now);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn offering(&self) -> bool {
        self.offers.typed.is_some() && self.offers.away.is_none() && !self.offers.list.is_empty()
    }

    fn offers_step(&mut self, down: bool, cx: &mut Context<Self>) {
        let o = &mut self.offers;
        let n = o.list.len().max(1);
        o.lit = if down { (o.lit + 1) % n } else { (o.lit + n - 1) % n };
        crate::scroll::show_row(&o.rows, 0., ROW, o.lit);
        cx.notify();
    }

    fn offers_away(&mut self, cx: &mut Context<Self>) {
        let o = &mut self.offers;
        o.away = o.typed.as_ref().map(|t| t.at.start);
        o.born = None;
        cx.notify();
    }

    /// What is lit written between the brackets, the caret after them.
    fn offers_take(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(typed), Some(offer)) = (self.offers.typed.clone(), self.offers.list.get(ix).cloned()) else { return };
        let mut with = offer.write;
        let mut at = typed.at;
        with.push_str("]]");
        at.end += typed.closed;
        let caret = at.start + with.len();
        self.offers.turn += 1;
        (self.offers.typed, self.offers.born) = (None, None);
        self.offers.list.clear();
        if let Some(editor) = self.canvas() {
            editor.update(cx, |e, cx| {
                e.apply_edits(vec![(at, with)], cx);
                e.set_selection_bytes(caret..caret, cx);
            });
        } else if let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) {
            state.update(cx, |s, cx| crate::sublime::put(s, crate::sublime::Edit { range: at, with, select: caret..caret }, window, cx));
        }
        cx.notify();
    }

    /// The keys of the card, heard before the text's own while it is out.
    pub(crate) fn offers_keys(&self, el: Div, cx: &mut Context<Self>) -> Div {
        if !self.offering() {
            return el;
        }
        macro_rules! on {
            ($el:expr, $what:ty, $does:expr) => {
                $el.capture_action(cx.listener(move |this, _: &$what, window: &mut Window, cx| {
                    cx.stop_propagation();
                    let does: fn(&mut Pane, &mut Window, &mut Context<Pane>) = $does;
                    does(this, window, cx);
                }))
            };
        }
        let up: fn(&mut Pane, &mut Window, &mut Context<Pane>) = |p, _, cx| p.offers_step(false, cx);
        let down: fn(&mut Pane, &mut Window, &mut Context<Pane>) = |p, _, cx| p.offers_step(true, cx);
        let take: fn(&mut Pane, &mut Window, &mut Context<Pane>) = |p, window, cx| p.offers_take(p.offers.lit, window, cx);
        let away: fn(&mut Pane, &mut Window, &mut Context<Pane>) = |p, _, cx| p.offers_away(cx);
        let el = on!(el, live::Up, up);
        let el = on!(el, live::Down, down);
        let el = on!(el, live::Enter, take);
        let el = on!(el, live::Tab, take);
        let el = on!(el, live::Escape, away);
        let el = on!(el, input::MoveUp, up);
        let el = on!(el, input::MoveDown, down);
        let el = on!(el, input::Enter, take);
        let el = on!(el, input::Indent, take);
        on!(el, input::Escape, away)
    }

    /// The card, over the window, under the brackets, or over them where there
    /// is no room under.
    pub(crate) fn draw_offers(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.offering() {
            return None;
        }
        let o = &self.offers;
        let caret = match self.canvas() {
            Some(editor) => editor.read(cx).caret_bounds()?,
            None => {
                let s = self.editor.as_ref()?.state.read(cx);
                s.range_to_bounds(&s.selected_range())?
            }
        };
        let theme = cx.theme().clone();
        let room = window.viewport_size();
        let tall = o.list.len().min(ROWS) as f32 * ROW + 10.;
        let below = f32::from(caret.bottom()) + 6. + tall < f32::from(room.height) - 8.;
        let top = if below { f32::from(caret.bottom()) + 6. } else { (f32::from(caret.top()) - 6. - tall).max(8.) };
        let left = f32::from(caret.left()).clamp(8., (f32::from(room.width) - WIDE - 8.).max(8.));
        let shown = o.born.map_or(1., |at| crate::widgets::run(at, crate::widgets::MENU_IN).0);
        let rows = o.list.iter().enumerate().map(|(ix, offer)| {
            let key = format!("offer-{ix}");
            let icon = match &offer.file {
                Some(f) => icons::icon(icons::files::path(&f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), theme.mode.is_dark()), px(14.)).into_any_element(),
                None => Icon::default().path("icons/hash.svg").with_size(px(13.)).text_color(theme.muted_foreground).into_any_element(),
            };
            div()
                .id(SharedString::from(key.clone()))
                .relative()
                .h(px(ROW))
                .flex_shrink_0()
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(7.))
                .cursor_pointer()
                .map(|d| if ix == o.lit { d.bg(theme.primary.opacity(0.14)).child(hover_layer(key)) } else { d.lights(key, theme.foreground.opacity(0.06)) })
                .child(div().flex_shrink_0().w(px(16.)).flex().justify_center().child(icon))
                .child(div().min_w_0().truncate().text_size(px(13.)).text_color(theme.foreground).child(offer.name.clone()))
                .when(!offer.detail.is_empty(), |d| d.child(div().flex_1()).child(div().max_w(px(120.)).truncate().text_size(px(11.5)).text_color(theme.muted_foreground).child(offer.detail.clone())))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        // The keyboard stays in the text.
                        window.prevent_default();
                        swallow_click(window, cx);
                        this.offers_take(ix, window, cx);
                    }),
                )
        });
        self.scrollers.name_over(&o.rows);
        Some(
            div()
                .id("offers")
                .absolute()
                .left(px(left))
                .top(px(top + (1. - shown) * if below { -4. } else { 4. }))
                .w(px(WIDE))
                .h(px(tall))
                .opacity(shown)
                .occlude()
                .rounded(px(12.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover)
                .shadow(float_shadow(&theme))
                .child(div().id("offers-rows").size_full().p(px(4.)).overflow_y_scroll().track_scroll(&o.rows).children(rows))
                .when(shown < 1., |d| d.child(crate::widgets::next_frame()))
                .into_any_element(),
        )
    }
}
