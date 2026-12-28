//! What stands beside the grid when asked for: what the chosen column holds,
//! in figures, or the chosen row as a list, every cell of it under its
//! column's name.

use file_core::table::query::{self, Cells, Figures};

use super::data::BookCells;
use super::*;
use crate::widgets::Lights as _;
use crate::i18n::phrase;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Which {
    Column,
    Row,
}

#[derive(Default)]
pub(super) struct Side {
    pub(super) open: Option<Which>,
    was: Option<Which>,
    /// The column's figures, and of which column and which cells.
    figures: Option<(u32, (u64, u64, usize), Figures)>,
    asked: Option<(u32, (u64, u64, usize), (u32, u32))>,
    scroll: ScrollHandle,
}

const WIDE: f32 = 248.;
/// The most of a cell's note that shows at once.
const NOTE_MOST: f32 = 320.;

impl SheetPane {
    /// A cell's note while the pointer is on it: who wrote it, its words
    /// and what was answered.
    pub(super) fn render_note(&self, geo: &Geo, theme: &gpui_component::Theme, pane: gpui::EntityId) -> Option<AnyElement> {
        let b = self.data.book()?;
        let at = |(r, c): (u32, u32)| gridcraft_core::CellRef::new(r, c);
        if self.grab.is_some() || self.edit.is_some() {
            self.note_held.set(false);
        }
        let on = match self.hit {
            Hit::Cell(r, c) | Hit::Edge(r, c) if self.grab.is_none() && self.edit.is_none() => Some((r, c)).filter(|p| b.sheet().comments.contains_key(&at(*p))),
            _ => None,
        }
        // A long one is gone to and scrolled, and stays while the pointer is on it.
        .or_else(|| self.noted.get().filter(|_| self.note_held.get()));
        if on.is_some() && self.noted.replace(on) != on {
            self.note_scroll.set_offset(point(px(0.), px(0.)));
        }
        let shown = crate::widgets::chosen("sheet-note-card", on.is_some());
        let cell = self.noted.get()?;
        let moving = shown != on.is_some() as u8 as f32;
        let note = b.sheet().comments.get(&at(cell)).filter(|_| shown > 0. || moving)?;
        let (place, room) = (self.cell_box(geo, cell.0, cell.1), self.frame.get().size);
        let said = |who: &str, words: &str| {
            v_flex().gap(px(2.)).when(!who.is_empty(), |d| d.child(div().text_size(px(11.)).text_color(theme.muted_foreground).child(who.to_string()))).child(div().text_size(px(12.5)).child(words.to_string()))
        };
        // More than its room is scrolled to.
        let long = self.note_scroll.max_offset().y > px(0.);
        let (held, most) = (self.note_held.clone(), (room.height - px(16.)).clamp(px(80.), px(NOTE_MOST)));
        Some(
            div()
                .id("sheet-note-card")
                .absolute()
                // At the other side of its cell where there is no room at this one.
                .map(|d| if place.right() + px(6. + 280.) > room.width && place.left() > room.width - place.right() { d.right(room.width - place.left() + px(6.)) } else { d.left(place.right() + px(6.)) })
                .map(|d| if place.top() > room.height * 0.6 { d.bottom(room.height - place.bottom()) } else { d.top(place.top()) })
                .max_w(px(280.))
                .rounded(px(10.))
                .bg(theme.popover)
                .border_1()
                .border_color(theme.border)
                .shadow(crate::widgets::float_shadow(theme))
                .text_color(theme.foreground)
                .opacity(shown)
                .when(moving, |d| d.child(crate::widgets::next_frame()))
                .when(long, |d| {
                    d.occlude().on_hover(move |on, _, cx| {
                        held.set(*on);
                        cx.notify(pane);
                    })
                })
                .child(
                    v_flex()
                        .id("sheet-note-lines")
                        .max_h(most)
                        .overflow_y_scroll()
                        .track_scroll(&self.note_scroll)
                        .py(px(10.))
                        .pl(px(10.))
                        .pr(px(14.))
                        .gap(px(8.))
                        .child(said(&note.author, &note.text).flex_shrink_0())
                        .children(note.replies.iter().map(|(who, words)| said(who, words).flex_shrink_0())),
                )
                .flashing_scrollbar(&self.note_scroll)
                .into_any_element(),
        )
    }

    /// The words of the note that shows, where they are more than its room.
    pub(super) fn note_scroller(&self) -> Option<ScrollHandle> {
        self.note_held.get().then(|| self.note_scroll.clone())
    }

    pub(super) fn side_turn(&mut self, which: Which, cx: &mut Context<Self>) {
        self.side.open = if self.side.open == Some(which) { None } else { Some(which) };
        self.side_again();
        cx.notify();
    }

    /// Another cell is chosen: the list is read from its top again.
    pub(super) fn side_again(&mut self) {
        self.follow();
        if self.side.open == Some(Which::Column) && self.side.figures.as_ref().is_some_and(|f| f.0 != self.sel.active.1) {
            self.side.scroll.set_offset(point(px(0.), px(0.)));
        }
    }

    /// The first and last row of the filled cells the chosen one stands
    /// among, in a workbook, where a sheet may have several tables.
    fn region(&self) -> (u32, u32) {
        let Some(b) = self.data.book() else { return (0, self.data.dims().0.saturating_sub(1)) };
        let r = gridcraft_engine::selection::current_region(b.sheet(), gridcraft_core::CellRef::new(self.sel.active.0, self.sel.active.1));
        (r.start.row, r.end.row)
    }

    /// What a column is called.
    pub(super) fn named(&self, c: u32) -> String {
        match &self.data {
            Data::Text(d) if d.head > 0 => d.table.cell(d.head as usize - 1, c as usize).trim().to_string(),
            Data::Book(_) => {
                let name = self.data.says(self.region().0, c);
                if query::number(&name).is_some() { String::new() } else { name }
            }
            _ => String::new(),
        }
    }

    fn ask_figures(&mut self, cx: &mut Context<Self>) {
        let key = (self.sel.active.1, self.data.key(), self.region());
        if self.side.asked == Some(key) {
            return;
        }
        self.side.asked = Some(key);
        let col = key.0 as usize;
        let (cells, rows): (Arc<dyn Cells + Send>, Vec<u32>) = match &self.data {
            Data::Text(d) => (Arc::new(d.table.clone()), d.body()),
            Data::Book(b) => {
                let used = b.used();
                let region = self.region();
                let top = region.0 + u32::from(!self.named(key.0).is_empty());
                let s = b.sheet();
                (Arc::new(BookCells(b.wb().clone(), b.ix(), used.0, used.1)), (top..=region.1).filter(|r| !s.is_row_hidden(*r)).collect())
            }
        };
        let job = cx.background_executor().spawn(async move { std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| query::figures(&*cells, &rows, col))).unwrap_or_default() });
        cx.spawn(async move |this, cx| {
            let out = job.await;
            let _ = this.update(cx, |this, cx| {
                if this.side.asked == Some(key) {
                    this.side.figures = Some((key.0, key.1, out));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn render_side(&mut self, theme: &gpui_component::Theme, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let on = self.side.open.is_some();
        if on {
            self.side.was = self.side.open;
        }
        let amount = self.motion.amount("sheet-side", on, cx);
        let at = amount.unwrap_or(if on { 1. } else { 0. });
        if at <= 0. {
            return None;
        }
        let which = self.side.was?;
        let body = match which {
            Which::Column => {
                if on {
                    self.ask_figures(cx);
                }
                self.render_column(theme, cx)
            }
            Which::Row => self.render_row(theme, cx),
        };
        Some(
            div()
                .flex_shrink_0()
                .w(px(WIDE * at))
                .h_full()
                .overflow_hidden()
                .border_l_1()
                .border_color(theme.border)
                .child(div().relative().w(px(WIDE)).h_full().opacity(at).child(div().id("sheet-side").size_full().overflow_y_scroll().track_scroll(&self.side.scroll).px(px(14.)).py(px(12.)).text_size(px(12.5)).child(body)).vertical_scrollbar(&self.side.scroll))
                .when(amount.is_some(), |d| d.child(crate::widgets::next_frame()))
                .into_any_element(),
        )
    }

    /// The side's scroller, for the router.
    pub fn side_scroll(&self) -> Option<ScrollHandle> {
        self.side.open.map(|_| self.side.scroll.clone())
    }

    fn render_column(&self, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> AnyElement {
        let col = self.sel.active.1;
        let name = self.named(col);
        let letter = gridcraft_core::col_to_letters(col);
        let head = h_flex().gap(px(8.)).items_baseline().child(div().min_w_0().truncate().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(if name.is_empty() { letter.clone() } else { name.clone() })).when(!name.is_empty(), |d| d.child(div().flex_shrink_0().text_color(theme.muted_foreground).child(letter)));
        // Those of the column before stay until the new ones are known, so
        // nothing in the list comes and goes.
        let Some((_, _, f)) = &self.side.figures else { return v_flex().child(head).into_any_element() };
        let figure = |words: &'static str, value: String| {
            h_flex().h(px(22.)).justify_between().gap(px(10.)).child(div().text_color(theme.muted_foreground).child(t(words))).child(div().min_w_0().truncate().child(value))
        };
        let n = crate::i18n::thousands;
        let mut list = v_flex().pt(px(8.)).child(figure(phrase("Filled"), n(f.cells - f.empty))).child(figure(phrase("Empty"), n(f.empty))).child(figure(phrase("Distinct"), n(f.values.len())));
        if f.numbers > 0 && f.numbers * 2 >= f.cells - f.empty {
            list = list
                .child(div().h(px(1.)).my(px(6.)).bg(theme.border))
                .child(figure(phrase("Sum"), strip::neat(f.sum)))
                .child(figure(phrase("Average"), strip::neat(f.mean)))
                .child(figure(phrase("Median"), strip::neat(f.median)))
                .child(figure(phrase("Min"), strip::neat(f.min)))
                .child(figure(phrase("Max"), strip::neat(f.max)))
                .child(figure(phrase("Standard Deviation"), strip::neat(f.spread)));
        }
        let most = f.values.first().map_or(1, |v| v.1).max(1);
        let wash = theme.foreground.opacity(0.07);
        // Figures that hardly repeat are told by how they spread.
        let spread = f.values.len() > 20 && f.values.len() * 3 > f.cells - f.empty && !f.bins.is_empty();
        let top = f.bins.iter().copied().max().unwrap_or(1).max(1) as f32;
        let spread_of = spread.then(|| h_flex().h(px(84.)).mt(px(12.)).items_end().gap(px(2.)).children(f.bins.iter().map(|n| div().flex_1().rounded_t(px(2.)).bg(theme.primary.opacity(0.45)).h(relative((*n as f32 / top).max(if *n > 0 { 0.03 } else { 0. }))))));
        let bars = (most > 1 && !spread).then(|| {
            v_flex().pt(px(6.)).mt(px(6.)).border_t_1().border_color(theme.border).gap(px(1.)).children(f.values.iter().take(40).enumerate().map(|(ix, (value, times))| {
                let empty = value.trim().is_empty();
                let find = value.clone();
                div()
                    .id(("sheet-often", ix))
                    .relative()
                    .h(px(24.))
                    .rounded(px(5.))
                    .overflow_hidden()
                    .lights(format!("sheet-often-{ix}"), wash)
                    .cursor_pointer()
                    .child(div().absolute().left_0().top(px(2.)).bottom(px(2.)).rounded(px(4.)).bg(theme.primary.opacity(0.14)).w(relative(*times as f32 / most as f32)))
                    .child(h_flex().relative().size_full().px(px(6.)).gap(px(8.)).justify_between().child(div().min_w_0().truncate().when(empty, |d| d.text_color(theme.muted_foreground)).child(if empty { t("Empty").to_string() } else { value.replace('\n', " ") })).child(div().flex_shrink_0().text_size(px(11.)).text_color(theme.muted_foreground).child(n(*times))))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        crate::widgets::swallow_click(window, cx);
                        this.next_said(&find, cx);
                        window.focus(&this.focus_handle(cx), cx);
                    }))
            }))
        });
        v_flex().child(head).child(list).children(spread_of).children(bars).into_any_element()
    }

    /// The next cell of the column that says this.
    fn next_said(&mut self, words: &str, cx: &mut Context<Self>) {
        let (r, c) = self.sel.active;
        let n = self.data.filled().0;
        let head = self.data.text().map_or(0, |d| d.head);
        let to = (r + 1..n).chain(head..(r + 1).min(n)).find(|r| self.data.says(*r, c) == words);
        if let Some(to) = to {
            self.choose(to, c, cx);
            self.look_at((to, c));
        }
    }

    fn render_row(&self, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> AnyElement {
        let (r, at) = self.sel.active;
        let n = self.data.filled().1.min(400);
        let wash = theme.foreground.opacity(0.07);
        v_flex()
            .gap(px(2.))
            .mx(px(-6.))
            .children((0..n).map(|c| {
                let (name, value) = (self.named(c), self.data.says(r, c));
                v_flex()
                    .id(("sheet-cell-of", c as usize))
                    .px(px(6.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .lights_or(format!("sheet-cell-of-{c}"), c == at, wash, theme.primary.opacity(0.12))
                    .cursor_pointer()
                    .child(div().text_size(px(11.)).text_color(theme.muted_foreground).truncate().child(if name.is_empty() { gridcraft_core::col_to_letters(c) } else { name }))
                    .child(div().min_h(px(17.)).child(value))
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        crate::widgets::swallow_click(window, cx);
                        this.select(r, c, cx);
                        window.focus(&this.focus_handle(cx), cx);
                        if e.click_count() >= 2 {
                            this.open(Place::Bar, window, cx);
                        }
                    }))
            }))
            .into_any_element()
    }
}
