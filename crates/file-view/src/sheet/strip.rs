//! What stands around the grid: the tools of a table that is a text, the bar
//! over it with the chosen cell's place and what is written in it, and the
//! foot with the workbook's sheets, the figures of what is chosen and how
//! the file is written.

use gpui_component::tooltip::ManagedTooltipExt as _;
use gpui_component::Icon;
use serde_json::json;
use file_core::table::query;

use super::side::Which;
use super::*;
use crate::widgets::Lights as _;
use crate::i18n::{phrase, thousands};
use crate::menu::Entry;
use crate::naming::{Naming, Over, CARET};
use crate::ribbon::{call, measure, menu, set, Hue, Set};
use crate::viewer::{foot_control, foot_folded, Form, FOOT_BUTTON, FOOT_CONTROL, FOOT_FOLDED, FOOT_ROUND};

/// How wide the chosen cell's place is, before what is written in it.
const NAME_W: f32 = 104.;
/// A line of what is written in the cell, and from the bar's top to it: whole points, which a field's line has.
const BAR_LINE: f32 = 19.;
const BAR_TOP: f32 = 6.2;

/// The figures of what is chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Sums {
    cells: u64,
    filled: u64,
    numbers: u64,
    sum: f64,
    min: f64,
    max: f64,
}

/// A figure as it is said: its thousands parted, and no more places after
/// the point than it has.
pub(super) fn neat(v: f64) -> String {
    if !v.is_finite() {
        return "–".into();
    }
    if v != 0. && (v.abs() >= 1e15 || v.abs() < 1e-4) {
        return format!("{v:.4e}");
    }
    let whole = format!("{:.4}", v.abs());
    let (a, b) = whole.split_once('.').unwrap_or((&whole, ""));
    let b = b.trim_end_matches('0');
    let a = thousands(a.parse::<usize>().unwrap_or(0));
    let sign = if v < 0. && (a != "0" || !b.is_empty()) { "−" } else { "" };
    // Where the thousands are parted by a point or a space, a comma is the point.
    let point = if matches!(crate::i18n::lang(), "de" | "es" | "fr") { ',' } else { '.' };
    if b.is_empty() { format!("{sign}{a}") } else { format!("{sign}{a}{point}{b}") }
}

/// The same for a program to read: no thousands parted, and a point for the point.
fn bare(v: f64) -> String {
    let said = format!("{v:.4}");
    let said = said.trim_end_matches('0').trim_end_matches('.');
    if !v.is_finite() || (v != 0. && (v.abs() >= 1e15 || v.abs() < 1e-4)) { v.to_string() } else if said == "-0" { "0".into() } else { said.into() }
}

/// A count in its words, its thousands parted.
pub(super) fn many(n: usize, one: &'static str, more: &'static str) -> String {
    let single = n == 1 || n == 0 && crate::i18n::lang() == "fr";
    tf(if single { one } else { more }, &[("n", &thousands(n))])
}

/// The sizes offered.
pub(super) const SIZES: [f32; 18] = [8., 9., 10., 10.5, 11., 12., 14., 16., 18., 20., 22., 24., 26., 28., 36., 48., 60., 72.];

impl SheetPane {
    /// The figures of what is chosen, kept until it or the cells change.
    /// Many cells are summed off the main thread.
    fn sums(&self, cx: &mut Context<Self>) -> Option<Sums> {
        let key = self.data.key();
        if let Some((sel, k, sums)) = &*self.figures.borrow() {
            if *sel == self.sel && *k == key {
                return *sums;
            }
        }
        let blocks = self.blocks();
        let cells: u64 = blocks.iter().map(|b| (b.r1 - b.r0 + 1) as u64 * (b.c1 - b.c0 + 1) as u64).sum();
        let mut now = None;
        match &self.data {
            Data::Book(b) => {
                let ranges: Vec<gridcraft_core::RangeRef> = blocks.iter().map(|g| gridcraft_core::RangeRef::new(gridcraft_core::CellRef::new(g.r0, g.c0), gridcraft_core::CellRef::new(g.r1, g.c1))).collect();
                let s = gridcraft_engine::display::stats(b.sheet(), &ranges);
                now = Some(Sums { cells, filled: s.count, numbers: s.numeric, sum: s.sum, min: s.min, max: s.max });
            }
            Data::Text(d) => {
                let work = {
                    let (table, shown) = (d.table.clone(), d.shown.clone());
                    move || {
                        let comma = query::Cells::comma(&table);
                        let mut out = Sums { cells, min: f64::INFINITY, max: f64::NEG_INFINITY, ..Default::default() };
                        for g in &blocks {
                            for r in g.r0..=g.r1 {
                                let row = table.row(shown.as_ref().map_or(r as usize, |s| s.get(r as usize).map_or(usize::MAX, |r| *r as usize)));
                                for cell in row.iter().take(g.c1 as usize + 1).skip(g.c0 as usize).filter(|c| !c.is_empty()) {
                                    out.filled += 1;
                                    if let Some(v) = query::figure(cell, comma) {
                                        out.numbers += 1;
                                        out.sum += v;
                                        out.min = out.min.min(v);
                                        out.max = out.max.max(v);
                                    }
                                }
                            }
                        }
                        out
                    }
                };
                if cells <= 20_000 {
                    now = Some(work());
                } else {
                    let (sel, job) = (self.sel.clone(), cx.background_executor().spawn(async move { std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).ok() }));
                    cx.spawn(async move |this, cx| {
                        let out = job.await;
                        let _ = this.update(cx, |this, cx| {
                            if let Some((s, k, slot)) = &mut *this.figures.borrow_mut() {
                                if *s == sel && *k == key {
                                    *slot = out;
                                }
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
        }
        *self.figures.borrow_mut() = Some((self.sel.clone(), key, now));
        now
    }

    /// How many rows of a workbook's table its filter shows, of how many. Counted once for the cells as they are.
    fn let_through(&self) -> Option<(usize, usize)> {
        let key = self.data.key();
        if let Some((_, n)) = self.let_through.get().filter(|(k, _)| *k == key) {
            return n;
        }
        let n = self.data.book().and_then(|b| {
            let s = b.sheet();
            let range = s.autofilter.as_ref().filter(|a| !a.criteria.is_empty())?.range;
            let all = (range.end.row.min(b.used().0.saturating_sub(1))).saturating_sub(range.start.row) as usize;
            let gone = s.rows.range(range.start.row + 1..=range.end.row.max(range.start.row + 1)).filter(|(_, i)| i.hidden).count();
            Some((all.saturating_sub(gone), all))
        });
        self.let_through.set(Some((key, n)));
        n
    }

    /// The tools of a table that is a text file. A workbook's are
    /// `tools.rs`'s.
    pub(super) fn text_page(&self) -> Vec<Set<Self>> {
        // One that `menu_act` answers, by its id there.
        macro_rules! act {
            ($id:literal, $icon:literal, $words:expr, $does:literal) => {
                call($id, $icon, $words, |this: &mut Self, w, cx| this.menu_act($does, w, cx))
            };
        }
        let filtered = self.any_filter();
        let open = |which| self.side.open == Some(which);
        let mut rest = vec![
            act!("table-turn", "icons/table-transpose.svg", phrase("Transpose"), "transpose"),
            call("table-text", "icons/letter-case.svg", phrase("Change Text…"), |this: &mut Self, w, cx| this.under("table-text", "text", w, cx)),
            act!("table-repeated", "icons/copy-minus.svg", phrase("Remove Duplicates"), "repeated"),
        ];
        // A Parquet file's columns have names whatever is in them.
        if let Some(d) = self.data.text().filter(|d| d.shape.is_none()) {
            rest.insert(0, act!("table-head", "icons/table-row.svg", phrase("First Row as Header"), "head").lit(d.head > 0));
        }
        vec![
            set(Hue::Lay, vec![
                menu(
                    "table-sort",
                    "icons/sort-ascending.svg",
                    phrase("Sort"),
                    vec![Entry::choice("sort-up", "icons/sort-ascending.svg", t("Sort Ascending")), Entry::choice("sort-down", "icons/sort-descending.svg", t("Sort Descending"))],
                ),
                act!("table-filter", "icons/filter.svg", phrase("Filter"), "filter").lit(filtered),
                act!("table-filter-off", "icons/filter-off.svg", phrase("Clear Filters"), "filter-off").live(filtered),
            ]),
            set(Hue::Put, vec![
                act!("table-row-above", "icons/row-insert-top.svg", phrase("Insert Row Above (⌥↑)"), "row-above"),
                act!("table-row-below", "icons/row-insert-bottom.svg", phrase("Insert Row Below (⌥↓)"), "row-below"),
                act!("table-col-left", "icons/column-insert-left.svg", phrase("Insert Column Left (⌥←)"), "col-left"),
                act!("table-col-right", "icons/column-insert-right.svg", phrase("Insert Column Right (⌥→)"), "col-right"),
                act!("table-rows-out", "icons/row-remove.svg", phrase("Delete Row (⌘⌫)"), "rows-out"),
                act!("table-cols-out", "icons/column-remove.svg", phrase("Delete Column"), "cols-out"),
            ]),
            set(Hue::Data, vec![
                call("table-figures", "icons/chart-histogram.svg", phrase("Column Statistics"), |this: &mut Self, _, cx| this.side_turn(Which::Column, cx)).lit(open(Which::Column)).reads(),
                call("table-record", "icons/list-details.svg", phrase("Row Details"), |this: &mut Self, _, cx| this.side_turn(Which::Row, cx)).lit(open(Which::Row)).reads(),
            ]),
            set(Hue::Text, rest),
            set(Hue::Plain, vec![call("table-find", "icons/search.svg", phrase("Find (⌘F)"), |this: &mut Self, w, cx| this.find_turn(false, w, cx)).lit(self.finding()).reads()]),
        ]
    }

    /// How large its cells are, for the foot.
    pub(crate) fn size_now(&self) -> crate::viewer::SizeNow {
        crate::viewer::SizeNow { fit: self.shown, percent: self.zoom, fits: Some(phrase("Fit Page")), wide: false, whole: None }
    }

    /// The faces offered: the one here, those the workbook uses, and the
    /// usual ones this machine has.
    pub(super) fn fonts(&self, now: &str, cx: &App) -> Vec<String> {
        const USUAL: [&str; 22] = ["Aptos", "Arial", "Avenir Next", "Calibri", "Cambria", "Consolas", "Courier New", "Garamond", "Georgia", "Helvetica Neue", "Menlo", "Optima", "Palatino", "Segoe UI", "Tahoma", "Times New Roman", "Trebuchet MS", "Verdana", "PingFang SC", "Songti SC", "Hiragino Sans", "Microsoft YaHei"];
        let have: std::collections::HashSet<String> = cx.text_system().all_font_names().into_iter().chain(crate::office_faces::families()).collect();
        let mut out = vec![now.to_string()];
        if let Some(b) = self.data.book() {
            for (_, s) in b.wb().styles.iter() {
                out.push(s.font.name.clone());
            }
        }
        out.extend(USUAL.iter().filter(|f| have.contains(**f)).map(|f| f.to_string()));
        let mut seen = std::collections::HashSet::new();
        out.retain(|f| seen.insert(f.clone()));
        out.truncate(40);
        out[1..].sort_by_key(|f| f.to_lowercase());
        out
    }

    /// The caret where the bar was pressed, or the line that has it would stand in the place of the one read.
    fn bar_caret(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.written(cx);
        if self.edit.is_none() || self.bar_tall {
            return;
        }
        let line = words.split('\n').next().unwrap_or_default().to_string();
        let run = TextRun { len: line.len(), font: font(cx.theme().font_family.clone()), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
        let caret = window.text_system().shape_line(line.into(), px(12.), &[run], None).closest_index_for_x(at.x - px(NAME_W + 10.));
        self.field.update(cx, |s, cx| s.set_selected_range(caret..caret, cx));
    }

    /// The chosen cell's place and what is written in it.
    pub(super) fn render_bar(&self, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> AnyElement {
        let (r, c) = self.edit.as_ref().map_or(self.sel.active, |e| e.at);
        let writing = self.edit.as_ref().is_some_and(|e| e.place == Place::Bar);
        let words = if self.edit.is_some() { self.written(cx) } else { self.data.holds(r, c) };
        let tall = if self.bar_tall { 92. } else { 30. };
        let wash = theme.foreground.opacity(0.05);
        let lines = words.contains('\n') || words.chars().count() > 90 || self.bar_tall;
        h_flex()
            .id("sheet-bar")
            .flex_shrink_0()
            .w_full()
            .h(px(tall))
            .items_start()
            .border_b_1()
            .border_color(theme.border)
            .text_size(px(12.))
            .child(
                h_flex()
                    .id("sheet-name")
                    .flex_shrink_0()
                    .w(px(NAME_W))
                    .h(px(29.))
                    .px(px(10.))
                    .border_r_1()
                    .border_color(theme.border)
                    .text_color(theme.muted_foreground)
                    .when(!self.naming, |d| d.lights("sheet-name", wash).cursor_text().child(div().min_w_0().truncate().child(self.place_name())))
                    .when(self.naming, |d| d.cursor_text().child(div().flex_1().min_w_0().mr(px(-CARET)).child(Input::new(&self.name_field).in_place())))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if !this.naming && this.commit(None, window, cx) {
                            this.name_open(window, cx);
                        }
                    })),
            )
            .child(
                div()
                    .id("sheet-words")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .when(writing, |d| d.child(div().size_full().pl(px(10.)).pt(px(BAR_TOP)).child(crate::naming::lines(&self.field, px(12.), px(BAR_LINE), theme.foreground).on_secondary_click(self.field_ask(cx)))))
                    .when(!writing, |d| {
                        d.cursor_text().px(px(10.)).pt(px(BAR_TOP)).line_height(px(BAR_LINE)).child(div().when(!self.bar_tall, |d| d.truncate()).child(if self.bar_tall { words } else { words.replace('\n', " ") })).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, e: &MouseDownEvent, window, cx| {
                                window.prevent_default();
                                match this.edit.as_mut() {
                                    Some(e) => {
                                        (e.place, e.over) = (Place::Bar, false);
                                        window.focus(&this.focus_handle(cx), cx);
                                        cx.notify();
                                    }
                                    None => this.open(Place::Bar, window, cx),
                                }
                                this.bar_caret(e.position, window, cx);
                            }),
                        )
                    }),
            )
            .when(lines, |d| {
                d.child(
                    div()
                        .id("sheet-bar-tall")
                        .flex_shrink_0()
                        .size(px(22.))
                        .m(px(3.5))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .text_color(theme.muted_foreground)
                        .lights("sheet-bar-tall", wash)
                        .cursor_pointer()
                        .child(Icon::default().path(if self.bar_tall { "icons/chevron-up.svg" } else { "icons/chevron-down.svg" }).with_size(px(13.)))
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.bar_tall = !this.bar_tall;
                            cx.notify();
                        })),
                )
            })
            .into_any_element()
    }

    // -- the foot --------------------------------------------------------------------

    /// What is said of the cells chosen, or with one of them of the table: each
    /// figure by its name with its number, or in words alone.
    fn figures_told(&self, cx: &mut Context<Self>) -> Vec<Told> {
        if let Some(s) = self.sums(cx).filter(|s| s.cells > 1 && !self.single()) {
            let mut all = Vec::new();
            if s.numbers > 0 {
                all.extend([Told::Figure(phrase("Sum"), s.sum), Told::Figure(phrase("Average"), s.sum / s.numbers as f64), Told::Figure(phrase("Min"), s.min), Told::Figure(phrase("Max"), s.max)]);
            }
            all.push(Told::Figure(phrase("Count"), s.filled as f64));
            return all;
        }
        let n = self.data.filled();
        // A chart's own sheet and an empty one have nothing to say.
        if n == (0, 0) {
            return Vec::new();
        }
        let all = self.data.text().map_or(n.0, |d| d.table.rows() as u32 - d.head.min(d.table.rows() as u32)) as usize;
        let shown = self.data.text().filter(|d| d.shown.is_some()).map(|d| d.rows().saturating_sub(d.head) as usize);
        let (shown, all) = self.let_through().map_or((shown, all), |(some, of)| (Some(some), of));
        let rows = match shown {
            Some(shown) => tf("{n} of {all} rows", &[("n", &thousands(shown)), ("all", &thousands(all))]),
            None => many(all, phrase("{n} row"), phrase("{n} rows")),
        };
        vec![Told::Words(rows), Told::Words(many(n.1 as usize, phrase("{n} column"), phrase("{n} columns")))]
    }

    /// Each sheet that is not hidden, with how wide its tab is.
    pub(crate) fn sheets(&self, cx: &App) -> Vec<SheetTab> {
        let Some(b) = self.data.book() else { return Vec::new() };
        let color = |s: &gridcraft_model::Sheet| s.tab_color.and_then(|c| c.resolve(&b.wb().theme)).map(|[r, g, b]| gpui::rgb((r as u32) << 16 | (g as u32) << 8 | b as u32).into());
        b.wb().sheets.iter().enumerate().filter(|(_, s)| s.visibility == gridcraft_model::Visibility::Visible).map(|(ix, s)| {
            let color = color(s);
            // One being named is as wide as what is written.
            if let Some(typed) = self.tab_named.as_ref().filter(|n| n.of == ix).map(|n| n.typed(cx)) {
                return SheetTab { ix, wide: sheet_w(&typed, color.is_some(), cx) + 2., name: typed.into(), color };
            }
            SheetTab { ix, name: s.name.clone().into(), wide: sheet_w(&s.name, color.is_some(), cx) + 2., color }
        }).collect()
    }

    /// What separates a text's cells, by its name, and its encoding where that
    /// is not the usual one.
    fn sep_said(&self) -> Option<(char, Option<SharedString>)> {
        let d = self.data.text().filter(|d| d.shape.is_none())?;
        Some((d.table.sep(), (!d.coding.is_plain()).then(|| SharedString::from(d.coding.name().to_string()))))
    }

    /// How wide the foot's part that is a table's is, in this form. Its sheets
    /// scroll where they are more than their share of `whole`.
    pub(crate) fn foot_w(&self, form: &Form, sheets: &[SheetTab], whole: f32, cx: &App) -> f32 {
        let tabs = match (self.data.book().is_some(), form.tabs) {
            (false, _) => 0.,
            (_, true) => sheets.iter().map(|s| s.wide).sum::<f32>().min((whole * 0.4).max(110.)) + FOOT_BUTTON + 2.,
            (_, false) => 90.,
        };
        tabs + self.beside_sheets(form, cx)
    }

    /// How wide what stands after the sheets is.
    fn beside_sheets(&self, form: &Form, cx: &App) -> f32 {
        // As wide as the figures usually are, which are not summed for this:
        // with the real ones the bar changed its form as the cells were chosen.
        let figures = match form.figures {
            2 if self.single() => 150.,
            2 => 400.,
            1 => 120.,
            _ => FOOT_FOLDED,
        };
        let parted = self.sep_said().map_or(0., |(sep, coding)| if form.names { measure(sep_name(sep), 11.5, FontWeight::NORMAL, cx) + 12. + coding.map_or(0., |c| measure(&c, 11.5, FontWeight::NORMAL, cx) + 14.) } else { FOOT_BUTTON } + 2.);
        8. + figures + parted
    }

    /// The sheets, the figures of what is chosen and how the file is written:
    /// what the window's foot has of a table (`viewer/foot.rs`), in so much of
    /// it. `round` is its first control's corner in the window's.
    pub(crate) fn foot(&self, form: &Form, sheets: Vec<SheetTab>, room: f32, round: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = &crate::look::on_chrome(cx.theme());
        let told = self.figures_told(cx);
        let at = &self.anchors;
        let mut row = h_flex().w(px(room)).gap(px(2.)).overflow_hidden();
        let more = |id: &'static str, icon: &'static str, words: String| {
            foot_folded(foot_control(id, true, theme), icon).child(crate::widgets::anchor(at, id)).managed_tooltip(move |window, cx| crate::widgets::tip(words.clone(), window, cx))
        };
        if let (Some(b), true) = (self.data.book(), form.tabs) {
            let now = b.ix();
            let wash = theme.foreground.opacity(0.07);
            // Those there is no room for are in a list as well.
            let list = (sheets.iter().map(|s| s.wide).sum::<f32>() + self.beside_sheets(form, cx) + FOOT_BUTTON + 4. > room).then(|| {
                let words = SharedString::from(t("Sheets"));
                foot_control(SHEETS, true, theme)
                    .w(px(FOOT_BUTTON))
                    .justify_center()
                    .rounded_bl(px(round))
                    .child(crate::widgets::anchor(at, SHEETS))
                    .child(Icon::default().path("icons/menu.svg").with_size(px(13.)))
                    .managed_tooltip(move |window, cx| crate::widgets::tip(words.clone(), window, cx))
                    .on_click(cx.listener(|this, _, window, cx| this.drop_sheets(window, cx)))
            });
            // As many of them as are whole in the room there is, the one
            // showing among them when it is another or the room is.
            let have = room - self.beside_sheets(form, cx) - FOOT_BUTTON * 2. - 12.;
            let whole = list.is_some().then(|| {
                let wide: Vec<f32> = sheets.iter().map(|s| s.wide).collect();
                if self.tabs_for.replace((now, room)) != (now, room) {
                    let n = sheets.iter().position(|s| s.ix == now).unwrap_or(0);
                    let from = first_with(&wide, n, -f32::from(self.tabs_at.offset().x), have);
                    self.tabs_at.set_offset(point(px(-wide[..from].iter().sum::<f32>()), px(0.)));
                }
                whole_from(&wide, -f32::from(self.tabs_at.offset().x), have)
            });
            let round = if list.is_some() { FOOT_ROUND } else { round };
            // Those in view and a room either way: the rest are room alone.
            let off = -f32::from(self.tabs_at.offset().x);
            let (from, to) = in_view(&sheets, off - room, off + 2. * room);
            let gone = |all: &[SheetTab]| (!all.is_empty()).then(|| div().flex_shrink_0().w(px(all.iter().map(|s| s.wide).sum::<f32>() - 2.)));
            let (before, after) = (gone(&sheets[..from]), gone(&sheets[to..]));
            let near = sheets.into_iter().skip(from).take(to - from);
            let tabs = h_flex().id("sheet-tabs").flex_shrink(1.).min_w_0().rounded_bl(px(round)).overflow_x_scroll().track_scroll(&self.tabs_at).when_some(whole, |d, w| d.max_w(px(w - 2.))).gap(px(2.)).children(before).children(near.enumerate().map(|(n, SheetTab { ix, name, wide, color })| {
                let here = ix == now;
                h_flex()
                    .id(("sheet-tab", ix))
                    .flex_shrink_0()
                    .h(px(FOOT_CONTROL))
                    // To the point, for the row begins and ends between two.
                    .w(px(wide - 2.))
                    .justify_center()
                    .whitespace_nowrap()
                    .gap(px(6.))
                    .rounded(px(FOOT_ROUND))
                    .when(n == 0 && from == 0, |d| d.rounded_bl(px(round)))
                    .text_size(px(12.))
                    .when(here, |d| d.text_color(theme.foreground))
                    .lights_or(format!("sheet-tab-{}-{ix}", cx.entity_id()), here, wash, theme.primary.opacity(0.14))
                    .cursor_pointer()
                    .children(color.map(|c| div().size(px(7.)).rounded_full().bg(c)))
                    .map(|d| match self.tab_named.as_ref().filter(|n| n.of == ix) {
                        Some(naming) => d.px(px(10.)).child(naming.draw(false, Self::tab_named, cx)),
                        None => d.child(name),
                    })
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        crate::widgets::swallow_click(window, cx);
                        this.show_sheet(ix, window, cx);
                        window.focus(&this.focus_handle(cx), cx);
                        if e.click_count() >= 2 && this.edit.is_none() {
                            this.name_tab(ix, window, cx);
                        }
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        // What is written goes in first, a formula among it.
                        if !this.commit(None, window, cx) {
                            return;
                        }
                        this.show_sheet(ix, window, cx);
                        this.menu_at = e.position;
                        let list = this.tab_menu(ix);
                        this.menus.show("sheet", e.position, list);
                        cx.notify();
                    }))
            })).children(after);
            row = row.children(list).child(tabs).child(
                foot_control("sheet-add", true, theme)
                    .w(px(FOOT_BUTTON))
                    .justify_center()
                    .child(Icon::default().path("icons/plus.svg").with_size(px(13.)))
                    .on_click(cx.listener(|this, _, window, cx| this.menu_act("sheet-add", window, cx))),
            );
        } else if let Some(b) = self.data.book() {
            // One button by the name of the sheet showing, and the rest in what it drops.
            let name = b.sheet().name.clone();
            row = row.child(
                foot_control(SHEETS, true, theme)
                    .flex_shrink(1.)
                    .min_w_0()
                    .px(px(8.))
                    .gap(px(4.))
                    .rounded_bl(px(round))
                    .text_size(px(12.))
                    .text_color(theme.foreground)
                    .bg(theme.primary.opacity(0.14))
                    .child(crate::widgets::anchor(at, SHEETS))
                    .map(|d| match &self.tab_named {
                        Some(naming) => d.child(div().flex().w(px((measure(&naming.typed(cx), 12., FontWeight::NORMAL, cx) + CARET).min(room * 0.6))).child(naming.draw(false, Self::tab_named, cx))),
                        None => d.child(div().min_w_0().truncate().child(name)),
                    })
                    .child(Icon::default().path("icons/chevron-up.svg").with_size(px(9.)))
                    .on_click(cx.listener(|this, _, window, cx| this.drop_sheets(window, cx))),
            );
        }
        row = row.child(div().flex_1().min_w(px(4.)));
        let figure = |told: &Told, cx: &mut Context<Self>| match told {
            Told::Words(words) => div().px(px(5.)).flex_shrink_0().child(words.clone()).into_any_element(),
            Told::Figure(name, v) => {
                let v = *v;
                foot_control(name, true, theme)
                    .gap(px(5.))
                    .px(px(5.))
                    .child(div().child(t(name)))
                    .child(div().text_color(theme.foreground).child(neat(v)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        crate::widgets::swallow_click(window, cx);
                        this.copy_figure(v, cx)
                    }))
                    .into_any_element()
            }
        };
        row = match (form.figures, told.first()) {
            (2, _) => {
                let all: Vec<_> = told.iter().map(|w| figure(w, cx)).collect();
                // One there is no room for goes under the others, out of sight, whole.
                row.child(h_flex().id("sheet-figures").flex_shrink_0().max_w(px(room * 0.6)).h(px(FOOT_CONTROL)).items_start().content_start().flex_wrap().overflow_hidden().gap(px(2.)).children(all.into_iter().map(|w| h_flex().flex_shrink_0().h(px(FOOT_CONTROL)).items_center().child(w))))
            }
            (1, Some(first)) => row.child(
                foot_control(FIGURES, true, theme)
                    .px(px(6.))
                    .gap(px(5.))
                    .child(crate::widgets::anchor(at, FIGURES))
                    .map(|d| match first {
                        Told::Words(words) => d.child(words.clone()),
                        Told::Figure(name, v) => d.child(t(name)).child(div().text_color(theme.foreground).child(neat(*v))),
                    })
                    .child(Icon::default().path("icons/chevron-up.svg").with_size(px(9.)))
                    .on_click(cx.listener(|this, _, window, cx| this.drop_told(window, cx))),
            ),
            (_, Some(first)) => row.child(more(FIGURES, "icons/sum.svg", first.said()).on_click(cx.listener(|this, _, window, cx| this.drop_told(window, cx)))),
            _ => row,
        };
        if let Some((sep, coding)) = self.sep_said() {
            let hint = [Some(SharedString::from(sep_name(sep))), coding.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ");
            row = row
                .child(
                    foot_control("sheet-sep", true, theme)
                        .child(crate::widgets::anchor(at, "sheet-sep"))
                        .map(|d| match form.names {
                            true => d.px(px(6.)).child(sep_name(sep)),
                            false => d.w(px(FOOT_BUTTON)).justify_center().child(Icon::default().path("icons/columns-2.svg").with_size(px(13.))).managed_tooltip(move |window, cx| crate::widgets::tip(hint.clone(), window, cx)),
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            crate::widgets::swallow_click(window, cx);
                            let list = [(',', "sep-comma"), ('\t', "sep-tab"), (';', "sep-semicolon"), ('|', "sep-bar")].into_iter().map(|(s, id)| Entry::Choice { id: id.into(), icon: "icons/columns-2.svg", label: sep_name(s).into(), picture: false, chosen: s == sep }).collect();
                            this.drop_under("sheet-sep", list, cx);
                        })),
                )
                .children(coding.filter(|_| form.names).map(|c| div().px(px(6.)).child(c)));
        }
        row.into_any_element()
    }

    /// A sheet's name written on its tab. The sheet shows, so the tab does.
    pub(super) fn name_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit.is_some() && !self.commit(None, window, cx) {
            return;
        }
        self.show_sheet(ix, window, cx);
        let Some(name) = self.data.book().and_then(|b| b.wb().sheet(ix)).map(|s| s.name.clone()) else { return };
        self.tab_named = Some(Naming::begin(ix, &name, Self::tab_named, window, cx));
        cx.notify();
    }

    /// The naming is over. A name that cannot be a sheet's is said to be, and
    /// the sheet keeps the one it had.
    fn tab_named(&mut self, over: Over, window: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = self.tab_named.take() else { return };
        let (name, ix) = (naming.typed(cx).trim().to_string(), naming.of);
        let was = self.data.book().and_then(|b| b.wb().sheet(ix)).map(|s| s.name.clone());
        if over != Over::Undone && !name.is_empty() && was.is_some_and(|was| was != name) {
            self.run("sheet.rename", json!({"sheet": ix, "name": name}), cx);
        }
        if over != Over::Left {
            window.focus(&self.focus_handle(cx), cx);
        }
        cx.notify();
    }

    fn copy_figure(&mut self, v: f64, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(bare(v)));
        self.tell(tf("{what} copied.", &[("what", &neat(v))]), cx);
    }

    /// Every sheet, the one showing marked, and one more.
    fn drop_sheets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::widgets::swallow_click(window, cx);
        let now = self.data.book().map(|b| b.ix());
        let mut list: Vec<Entry> = self.sheets(cx).into_iter().map(|SheetTab { ix, name, .. }| Entry::Choice { id: format!("sheet-go:{ix}").into(), icon: "icons/insert-table.svg", label: name, picture: false, chosen: Some(ix) == now }).collect();
        list.extend([Entry::Rule, Entry::choice("sheet-add", "icons/plus.svg", t("Insert Sheet"))]);
        self.drop_under(SHEETS, list, cx);
    }

    /// Every figure, each copied by a press on it.
    fn drop_told(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::widgets::swallow_click(window, cx);
        let list = self
            .figures_told(cx)
            .into_iter()
            .map(|told| match told {
                Told::Words(words) => Entry::Note(words.into()),
                Told::Figure(_, v) => Entry::choice(format!("figure:{v}"), "icons/copy.svg", told.said()),
            })
            .collect();
        self.drop_under(FIGURES, list, cx);
    }

    /// A choice of either. Whether it was one.
    pub(super) fn foot_act(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(v) = id.strip_prefix("figure:").and_then(|v| v.parse().ok()) {
            self.copy_figure(v, cx);
            return true;
        }
        let Some(ix) = id.strip_prefix("sheet-go:").and_then(|n| n.parse().ok()) else { return false };
        self.show_sheet(ix, window, cx);
        window.focus(&self.focus_handle(cx), cx);
        true
    }
}

/// One thing the foot says of the cells.
#[derive(Clone, Debug, PartialEq)]
enum Told {
    Figure(&'static str, f64),
    Words(String),
}

impl Told {
    fn said(&self) -> String {
        match self {
            Told::Figure(name, v) => format!("{}  {}", t(name), neat(*v)),
            Told::Words(words) => words.clone(),
        }
    }
}

/// The foot's buttons that drop the sheets, and the figures.
const SHEETS: &str = "sheet-list";
const FIGURES: &str = "sheet-told";

fn sep_name(sep: char) -> &'static str {
    match sep {
        '\t' => t("Tab"),
        ';' => t("Semicolon"),
        '|' => t("Pipe"),
        _ => t("Comma"),
    }
}

/// Which tab the row begins at to have the `n`th whole in `have`: the one it
/// begins at now, `off` along, where that will do.
fn first_with(wide: &[f32], n: usize, off: f32, have: f32) -> usize {
    let before = |ix: usize| wide[..ix].iter().sum::<f32>();
    let least = (0..=n).find(|from| before(n + 1) - before(*from) <= have).unwrap_or(n);
    let now = (0..wide.len()).find(|ix| before(*ix) >= off - 1.).unwrap_or(0);
    now.clamp(least, n)
}

/// How wide the tabs that are whole are, from `off` along: all of `have`
/// where the row was scrolled to somewhere within one.
fn whole_from(wide: &[f32], off: f32, have: f32) -> f32 {
    let mut at = 0.;
    let Some(from) = wide.iter().position(|w| { let here = (at - off).abs() < 1.; at += w; here }) else { return have };
    let mut all = 0.;
    for w in &wide[from..] {
        if all + w > have && all > 0. {
            break;
        }
        all += w;
    }
    all.min(have)
}

/// The tabs that reach into a stretch of their row, from which to before which.
fn in_view(all: &[SheetTab], left: f32, right: f32) -> (usize, usize) {
    let mut at = 0.;
    let (mut from, mut to) = (all.len(), all.len());
    for (n, s) in all.iter().enumerate() {
        if at + s.wide > left && from == all.len() {
            from = n;
        }
        if at >= right {
            to = n;
            break;
        }
        at += s.wide;
    }
    (from.min(to), to)
}

/// A sheet at the foot: its place in the workbook, and how wide its tab is with
/// the gap after it.
pub(crate) struct SheetTab {
    ix: usize,
    name: SharedString,
    wide: f32,
    color: Option<Hsla>,
}

/// How wide a sheet's tab is.
fn sheet_w(name: &str, colored: bool, cx: &App) -> f32 {
    measure(name, 12., FontWeight::NORMAL, cx).ceil() + 20. + if colored { 13. } else { 0. }
}

#[cfg(test)]
mod tests {
    use super::{bare, first_with, neat, whole_from};

    #[test]
    fn the_foot_shows_whole_tabs_with_the_sheet_showing_among_them() {
        let wide = [50., 40., 60., 30., 80.];
        // The one showing is there already: nothing moves.
        assert_eq!((first_with(&wide, 1, 0., 100.), whole_from(&wide, 0., 100.)), (0, 90.));
        // One past the end comes in with as many before it as are whole.
        assert_eq!((first_with(&wide, 3, 0., 100.), whole_from(&wide, 90., 100.)), (2, 90.));
        assert_eq!((first_with(&wide, 4, 0., 100.), whole_from(&wide, 180., 100.)), (4, 80.));
        // And back; one wider than the room has all of it.
        assert_eq!((first_with(&wide, 0, 90., 100.), whole_from(&wide, 0., 30.)), (0, 30.));
        let tab = |wide| super::SheetTab { ix: 0, name: "".into(), wide, color: None };
        let all: Vec<_> = wide.into_iter().map(tab).collect();
        assert_eq!((super::in_view(&all, 0., 100.), super::in_view(&all, 60., 160.), super::in_view(&all, 200., 500.), super::in_view(&all, 900., 950.)), ((0, 3), (1, 4), (4, 5), (5, 5)));
        // Scrolled to within one, the row is as wide as its room.
        assert_eq!(whole_from(&wide, 20., 100.), 100.);
    }

    #[test]
    fn figures_are_said_plainly() {
        assert_eq!((neat(1234.5), neat(-2.), neat(0.), neat(1. / 3.)), ("1,234.5".into(), "−2".into(), "0".into(), "0.3333".into()));
        assert_eq!((bare(1234.5), bare(-2.), bare(-0.00001), bare(100.), bare(1. / 3.)), ("1234.5".into(), "-2".into(), "-0.00001".into(), "100".into(), "0.3333".into()));
        assert_eq!((neat(1e20), neat(0.00001), neat(f64::INFINITY)), ("1.0000e20".into(), "1.0000e-5".into(), "–".into()));
    }
}
