//! What stands around the grid: the tools of a table that is a text, the bar
//! over it with the chosen cell's place and what is written in it, and the
//! foot with the workbook's sheets, the figures of what is chosen and how
//! the file is written.

use gpui_component::Icon;
use file_core::table::query;

use super::side::Which;
use super::*;
use crate::widgets::Lights as _;
use crate::i18n::{phrase, thousands};
use crate::menu::Entry;
use crate::office_ui::{step, strip_button, view_row, zoom_parts, Lit};
use crate::ribbon::{call, menu, set, Hue, Set};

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

    /// How large: at the strip's right end, as every pane has its zoom.
    pub fn view_strip(&self, share: f32, cx: &mut Context<Self>) -> AnyElement {
        let [out, how, closer] = zoom_parts(["sheet-zoom-out", "sheet-zoom", "sheet-zoom-in"], (self.shown, self.zoom, phrase("Whole Page")), true, &self.anchors, cx);
        let find = self.finds_here().then(|| {
            strip_button("sheet-find-tool", "icons/search.svg", t("Find (⌘F)"), if self.finding() { Lit::On } else { Lit::Off }, true, cx.theme()).on_click(cx.listener(|this, _, window, cx| {
                crate::widgets::swallow_click(window, cx);
                this.find_turn(false, window, cx)
            }))
        });
        let one = crate::office_ui::view_one("sheet-view", None, self.shown.words(self.zoom, phrase("Whole Page")), true, &self.anchors, cx).on_click(cx.listener(|this, _, window, cx| {
            crate::widgets::swallow_click(window, cx);
            this.drop_view("sheet-view", crate::office_ui::view_rows(None), cx);
        }));
        let mut parts = Vec::new();
        parts.extend([
            out.on_click(cx.listener(|this, _, window, cx| {
                crate::widgets::swallow_click(window, cx);
                this.zoom_step(-1, cx);
            }))
            .into_any_element(),
            how.on_click(cx.listener(|this, _, window, cx| {
                crate::widgets::swallow_click(window, cx);
                this.drop_view("sheet-zoom", Vec::new(), cx);
            }))
            .into_any_element(),
            closer
                .on_click(cx.listener(|this, _, window, cx| {
                    crate::widgets::swallow_click(window, cx);
                    this.zoom_step(1, cx);
                }))
                .into_any_element(),
        ]);
        h_flex().flex_shrink_0().gap(px(2.)).children(find).child(view_row(parts, Some(one.into_any_element()), crate::office_ui::view_w(None, share, cx), share)).into_any_element()
    }

    /// The sizes there are, under the control that says which it is, after
    /// what else that one stands for.
    fn drop_view(&mut self, at: &'static str, mut list: Vec<Entry>, cx: &mut Context<Self>) {
        let now = (self.zoom * 100.).round() as i32;
        let fit = self.shown == Fit::Page;
        list.extend([Entry::Choice { id: "fit-page".into(), icon: "icons/focus-2.svg", label: t("Fit Page").into(), picture: false, chosen: fit }, Entry::Rule]);
        list.extend([50, 75, 90, 100, 125, 150, 200, 300].map(|z| Entry::Choice { id: format!("zoom-{z}").into(), icon: "icons/search.svg", label: format!("{z}%").into(), picture: false, chosen: !fit && z == now }));
        self.drop_under(at, list, cx);
    }

    /// How wide `view_strip` stands.
    pub fn view_wide(&self, share: f32, cx: &App) -> f32 {
        crate::office_ui::view_w(None, share, cx) + if self.finds_here() { step() } else { 0. }
    }

    /// Whether the find's button stands beside the zoom, as every Office
    /// file's does. A text's is among its tools.
    fn finds_here(&self) -> bool {
        self.data.book().is_some() && !crate::host::acts_apart()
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
                    .w(px(104.))
                    .h(px(29.))
                    .px(px(10.))
                    .border_r_1()
                    .border_color(theme.border)
                    .text_color(theme.muted_foreground)
                    .when(!self.naming, |d| d.lights("sheet-name", wash).cursor_text().child(div().min_w_0().truncate().child(self.place_name())))
                    .when(self.naming, |d| d.px(px(2.)).child(Input::new(&self.name_field).with_size(gpui_component::Size::Size(px(12. / 0.875))).appearance(false).bordered(false)))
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
                    .when(writing, |d| d.child(div().size_full().px(px(2.)).pt(px(3.)).child(Textarea::new(&self.field).with_size(gpui_component::Size::Size(px(12. / 0.875))).appearance(false).bordered(false).on_secondary_click(self.field_ask(cx)))))
                    .when(!writing, |d| {
                        d.cursor_text().px(px(10.)).pt(px(6.)).child(div().when(!self.bar_tall, |d| d.truncate()).child(if self.bar_tall { words } else { words.replace('\n', " ") })).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                window.prevent_default();
                                match this.edit.as_mut() {
                                    Some(e) => {
                                        (e.place, e.over) = (Place::Bar, false);
                                        window.focus(&this.focus_handle(cx), cx);
                                        cx.notify();
                                    }
                                    None => this.open(Place::Bar, window, cx),
                                }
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

    pub(super) fn render_foot(&self, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> AnyElement {
        let wash = theme.foreground.opacity(0.07);
        let press = |id: &'static str, words: String| {
            div().id(id).relative().flex_shrink_0().h(px(20.)).px(px(6.)).flex().items_center().rounded(px(5.)).lights(id, wash).cursor_pointer().child(crate::widgets::anchor(&self.anchors, id)).child(words).on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        };
        let sums = self.sums(cx).filter(|s| s.cells > 1 && !self.single());
        let n = self.data.filled();
        let mut words: Vec<AnyElement> = Vec::new();
        let figure = |name: &'static str, v: f64| {
            let text = neat(v);
            h_flex()
                .id(name)
                .gap(px(5.))
                .px(px(5.))
                .h(px(20.))
                .rounded(px(5.))
                .flex_shrink_0()
                .lights(format!("figure-{name}"), wash)
                .cursor_pointer()
                .child(div().child(t(name)))
                .child(div().text_color(theme.foreground).child(text.clone()))
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(bare(v)));
                    this.tell(tf("{what} copied.", &[("what", &text)]), cx);
                }))
                .into_any_element()
        };
        if let Some(s) = sums {
            if s.numbers > 0 {
                words.push(figure(phrase("Sum"), s.sum));
                words.push(figure(phrase("Average"), s.sum / s.numbers as f64));
                words.push(figure(phrase("Min"), s.min));
                words.push(figure(phrase("Max"), s.max));
            }
            words.push(figure(phrase("Count"), s.filled as f64));
        } else {
            let all = self.data.text().map_or(n.0, |d| d.table.rows() as u32 - d.head.min(d.table.rows() as u32)) as usize;
            let shown = self.data.text().filter(|d| d.shown.is_some()).map(|d| d.rows().saturating_sub(d.head) as usize);
            let (shown, all) = self.let_through().map_or((shown, all), |(some, of)| (Some(some), of));
            let rows = match shown {
                Some(shown) => tf("{n} of {all} rows", &[("n", &thousands(shown)), ("all", &thousands(all))]),
                None => many(all, phrase("{n} row"), phrase("{n} rows")),
            };
            words.push(div().px(px(5.)).flex_shrink_0().child(rows).into_any_element());
            words.push(div().px(px(5.)).flex_shrink_0().child(many(n.1 as usize, phrase("{n} column"), phrase("{n} columns"))).into_any_element());
        }
        let mut row = h_flex().flex_shrink_0().w_full().h(px(28.)).px(px(8.)).gap(px(2.)).border_t_1().border_color(theme.border).text_size(px(11.)).text_color(theme.muted_foreground)
            // A press beside its words leaves the keyboard with the grid.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default());
        if let Some(b) = self.data.book() {
            let now = b.ix();
            let tabs = h_flex().id("sheet-tabs").flex_shrink(1.).min_w_0().overflow_x_scroll().gap(px(2.)).children(b.wb().sheets.iter().enumerate().filter(|(_, s)| s.visibility == gridcraft_model::Visibility::Visible).map(|(ix, s)| {
                let here = ix == now;
                let color = s.tab_color.and_then(|c| c.resolve(&b.wb().theme)).map(|[r, g, b]| gpui::rgb((r as u32) << 16 | (g as u32) << 8 | b as u32));
                h_flex()
                    .id(("sheet-tab", ix))
                    .flex_shrink_0()
                    .h(px(22.))
                    .px(px(10.))
                    .gap(px(6.))
                    .rounded(px(6.))
                    .text_size(px(12.))
                    .when(here, |d| d.text_color(theme.foreground))
                    .lights_or(format!("sheet-tab-{}-{ix}", cx.entity_id()), here, wash, theme.primary.opacity(0.14))
                    .cursor_pointer()
                    .children(color.map(|c| div().size(px(7.)).rounded_full().bg(c)))
                    .child(s.name.clone())
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        crate::widgets::swallow_click(window, cx);
                        this.show_sheet(ix, window, cx);
                        window.focus(&this.focus_handle(cx), cx);
                        if e.click_count() >= 2 && this.edit.is_none() {
                            this.menu_at = e.position();
                            this.open_ask(menus::AskFor::Rename(ix), window, cx);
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
            }));
            row = row.child(tabs).child(
                div()
                    .id("sheet-add")
                    .flex_shrink_0()
                    .size(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .lights("sheet-add", wash)
                    .cursor_pointer()
                    .child(Icon::default().path("icons/plus.svg").with_size(px(13.)))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(cx.listener(|this, _, window, cx| this.menu_act("sheet-add", window, cx))),
            );
        }
        row = row.child(div().flex_1().min_w(px(8.)))            // One there is no room for goes under the others, out of sight, whole.
            .child(h_flex().id("sheet-figures").flex_shrink_0().max_w(gpui::relative(0.45)).h(px(20.)).items_start().content_start().flex_wrap().overflow_hidden().gap(px(2.)).children(words.into_iter().map(|w| h_flex().flex_shrink_0().h(px(20.)).items_center().child(w))));
        if let Some(d) = self.data.text().filter(|d| d.shape.is_none()) {
            let sep = d.table.sep();
            let name = |s: char| match s { '\t' => t("Tab"), ';' => t("Semicolon"), '|' => t("Pipe"), _ => t("Comma") };
            row = row.child(press("sheet-sep", name(sep).into()).on_click(cx.listener(move |this, _, window, cx| {
                crate::widgets::swallow_click(window, cx);
                let list = [(',', "sep-comma"), ('\t', "sep-tab"), (';', "sep-semicolon"), ('|', "sep-bar")].into_iter().map(|(s, id)| Entry::Choice { id: id.into(), icon: "icons/columns-2.svg", label: name(s).into(), picture: false, chosen: s == sep }).collect();
                this.drop_under("sheet-sep", list, cx);
            })));
            if !d.coding.is_plain() {
                row = row.child(div().px(px(6.)).child(d.coding.name()));
            }
        }
        row.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{bare, neat};

    #[test]
    fn figures_are_said_plainly() {
        assert_eq!((neat(1234.5), neat(-2.), neat(0.), neat(1. / 3.)), ("1,234.5".into(), "−2".into(), "0".into(), "0.3333".into()));
        assert_eq!((bare(1234.5), bare(-2.), bare(-0.00001), bare(100.), bare(1. / 3.)), ("1234.5".into(), "-2".into(), "-0.00001".into(), "100".into(), "0.3333".into()));
        assert_eq!((neat(1e20), neat(0.00001), neat(f64::INFINITY)), ("1.0000e20".into(), "1.0000e-5".into(), "–".into()));
    }
}
