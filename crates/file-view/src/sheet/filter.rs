//! A column's filter, in a card that drops from its name: its order, a rule
//! for its words or figures, and each thing it says with how often, ticked
//! or not. What is changed shows in the grid at once.

use std::collections::BTreeSet;

use file_core::table::query::{self, Cells, Filter, Rule};
use serde_json::json;

use super::data::BookCells;
use super::*;
use crate::widgets::Lights as _;
use crate::i18n::phrase;
use crate::menu::Entry;

pub(super) struct Pop {
    pub(super) col: u32,
    at: Point<Pixels>,
    born: Instant,
    /// What the column says and how often; none while it is being read.
    values: Option<Vec<(String, usize)>>,
    /// Those ticked off.
    off: BTreeSet<String>,
    rule: usize,
    list: UniformListScrollHandle,
}

/// The rules, each with whether something is typed beside it.
const RULES: [(&str, bool); 12] = [
    (phrase("Contains"), true),
    (phrase("Does Not Contain"), true),
    (phrase("Equals"), true),
    (phrase("Does Not Equal"), true),
    (phrase("Begins With"), true),
    (phrase("Ends With"), true),
    (phrase("Greater Than"), true),
    (phrase("Greater Than or Equal To"), true),
    (phrase("Less Than"), true),
    (phrase("Less Than or Equal To"), true),
    (phrase("Is Empty"), false),
    (phrase("Is Not Empty"), false),
];

fn rule(ix: usize, words: &str, comma: bool) -> Option<Rule> {
    let w = || words.to_string();
    if RULES[ix].1 && words.is_empty() {
        return None;
    }
    Some(match ix {
        0 => Rule::Contains(w()),
        1 => Rule::Lacks(w()),
        2 => Rule::Is(w()),
        3 => Rule::IsNot(w()),
        4 => Rule::Begins(w()),
        5 => Rule::Ends(w()),
        6 => Rule::Over(query::value(words, comma)?),
        7 => Rule::AtLeast(query::value(words, comma)?),
        8 => Rule::Under(query::value(words, comma)?),
        9 => Rule::AtMost(query::value(words, comma)?),
        10 => Rule::Empty,
        _ => Rule::Filled,
    })
}

/// Which rule one is, and the words beside it.
fn read_rule(r: &Rule, comma: bool) -> Option<(usize, String)> {
    let n = |v: &f64| if comma { v.to_string().replace('.', ",") } else { v.to_string() };
    Some(match r {
        Rule::Contains(w) => (0, w.clone()),
        Rule::Lacks(w) => (1, w.clone()),
        Rule::Is(w) => (2, w.clone()),
        Rule::IsNot(w) => (3, w.clone()),
        Rule::Begins(w) => (4, w.clone()),
        Rule::Ends(w) => (5, w.clone()),
        Rule::Over(v) => (6, n(v)),
        Rule::AtLeast(v) => (7, n(v)),
        Rule::Under(v) => (8, n(v)),
        Rule::AtMost(v) => (9, n(v)),
        Rule::Empty => (10, String::new()),
        Rule::Filled => (11, String::new()),
        Rule::In(_) | Rule::Matches(_) => return None,
    })
}

/// The same of a workbook's own comparison, where it is one of these.
fn read_custom(op: &str, value: &str) -> (usize, String) {
    let (from, to) = (value.starts_with('*'), value.len() > 1 && value.ends_with('*'));
    let bare = value.trim_matches('*').to_string();
    match (op, from, to) {
        (">", ..) => (6, value.into()),
        (">=", ..) => (7, value.into()),
        ("<", ..) => (8, value.into()),
        ("<=", ..) => (9, value.into()),
        ("<>", ..) if value.is_empty() => (11, bare),
        (_, ..) if value.is_empty() => (10, bare),
        ("<>", true, true) => (1, bare),
        ("<>", ..) => (3, value.into()),
        (_, true, true) => (0, bare),
        (_, false, true) => (4, bare),
        (_, true, false) => (5, bare),
        _ => (2, value.into()),
    }
}

impl SheetPane {
    /// Whether a column's filter keeps any row out, by its name's cell.
    pub(super) fn filtered(&self, c: u32, r: u32) -> bool {
        match &self.data {
            Data::Text(d) => d.filters.iter().any(|f| f.on && f.col == c as usize),
            Data::Book(b) => {
                let s = b.sheet();
                let at = gridcraft_core::CellRef::new(r, c);
                s.autofilter.as_ref().is_some_and(|a| a.range.contains(at) && a.criteria.iter().any(|(o, _)| *o == c - a.range.start.col)) || s.table_at(at).is_some_and(|t| !t.filter.is_empty() && t.filter.iter().any(|(o, _)| *o == c - t.range.start.col))
            }
        }
    }

    pub(super) fn any_filter(&self) -> bool {
        match &self.data {
            Data::Text(d) => d.filters.iter().any(|f| f.on),
            Data::Book(b) => b.sheet().autofilter.as_ref().is_some_and(|a| !a.criteria.is_empty()),
        }
    }

    /// The tool: a text's column chosen drops its filter; a workbook's
    /// cells are given the buttons, or lose them.
    pub(super) fn filter_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.data.book().is_some() {
            self.run("data.filter", json!({}), cx);
            return;
        }
        if let Some(d) = self.data.text_mut().filter(|d| d.head == 0 && d.table.rows() > 0) {
            // With no names there is nothing for a filter to drop from.
            d.head = 1;
            d.look_again();
        }
        self.open_pop(self.sel.active.1, window, cx);
    }

    pub(super) fn unfilter(&mut self, cx: &mut Context<Self>) {
        match &mut self.data {
            Data::Text(d) => {
                // The cell that is chosen stays where it is in the table.
                let row = d.row(self.sel.active.0);
                d.filters.clear();
                d.refilter();
                self.sel = Sel::at(row.min(u32::MAX as usize) as u32, self.sel.active.1);
                self.keep_inside();
                self.look_at(self.sel.active);
            }
            Data::Book(_) => {
                self.run("data.clearFilter", json!({}), cx);
            }
        }
        self.after(cx);
    }

    /// The rows a column's values are taken from: what every other filter
    /// lets through.
    fn others(&self, col: u32) -> Option<(Arc<dyn Cells + Send>, Vec<u32>, usize)> {
        Some(match &self.data {
            Data::Text(d) => {
                let rest: Vec<Filter> = d.filters.iter().filter(|f| f.col != col as usize).cloned().collect();
                let rows = query::fits(&d.table, d.head as usize, &rest, false);
                (Arc::new(d.table.clone()), rows, col as usize)
            }
            Data::Book(b) => {
                let s = b.sheet();
                let at = gridcraft_core::CellRef::new(self.sel.active.0, col);
                let range = s.autofilter.as_ref().map(|a| a.range).filter(|r| (r.start.col..=r.end.col).contains(&col)).or_else(|| s.table_at(at).map(|t| t.range))?;
                let used = b.used();
                // Rows kept out by this column's own filter are among them.
                let own = |r: &u32| !s.is_row_hidden(*r) || self.filtered(col, range.start.row);
                let rows = (range.start.row + 1..=range.end.row.min(used.0.saturating_sub(1))).filter(own).collect();
                (Arc::new(BookCells(b.wb().clone(), b.ix(), used.0, used.1)), rows, col as usize)
            }
        })
    }

    pub(super) fn open_pop(&mut self, col: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some((cells, rows, c)) = self.others(col) else { return };
        let geo = self.geo();
        self.reveal((self.sel.active.0, col));
        let head = match &self.data {
            Data::Text(d) => d.head.saturating_sub(1),
            Data::Book(_) => self.sel.active.0,
        };
        let b = self.cell_box(&geo, head, col);
        let at = self.frame.get().origin + point(b.left(), b.bottom() + px(4.));
        let (mut off, mut kind, mut words) = (BTreeSet::new(), 0, String::new());
        let mut only: Option<BTreeSet<String>> = None;
        if let Some(d) = self.data.text() {
            for f in d.filters.iter().filter(|f| f.col == c) {
                match &f.rule {
                    Rule::In(set) => only = Some(set.clone()),
                    r => (kind, words) = read_rule(r, query::Cells::comma(&d.table)).unwrap_or_default(),
                }
            }
        } else if let Some(b) = self.data.book() {
            let s = b.sheet();
            if let Some(a) = s.autofilter.as_ref() {
                for (_, f) in a.criteria.iter().filter(|(o, _)| *o + a.range.start.col == col) {
                    if let gridcraft_model::FilterCriterion::Custom { a, .. } = f {
                        (kind, words) = read_custom(&a.0, &a.1);
                    }
                    if let gridcraft_model::FilterCriterion::Values { values, blanks } = f {
                        let mut set: BTreeSet<String> = values.iter().cloned().collect();
                        if *blanks {
                            set.insert(String::new());
                        }
                        only = Some(set);
                    }
                }
            }
        }
        self.pop = Some(Pop { col, at, born: Instant::now(), values: None, off: std::mem::take(&mut off), rule: kind, list: UniformListScrollHandle::new() });
        self.pop_rule.update(cx, |s, cx| s.set_value(words, window, cx));
        self.pop_find.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        let job = cx.background_executor().spawn(async move { std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| query::figures(&*cells, &rows, c).values)).unwrap_or_default() });
        cx.spawn(async move |this, cx| {
            let values = job.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(p) = this.pop.as_mut().filter(|p| p.col == col) {
                    if let Some(only) = only {
                        p.off = values.iter().map(|v| v.0.clone()).filter(|v| !only.contains(v)).collect();
                    }
                    // In order of what they are, as a list to look through.
                    let mut values = values;
                    let comma = this.data.text().is_some_and(|d| query::Cells::comma(&d.table));
                    values.sort_by(|a, b| match (query::value(&a.0, comma), query::value(&b.0, comma)) {
                        (Some(x), Some(y)) => x.total_cmp(&y),
                        _ => query::natural(&a.0.to_lowercase(), &b.0.to_lowercase()),
                    });
                    p.values = Some(values);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The filter as the card has it, put to the rows.
    pub(super) fn pop_apply(&mut self, cx: &mut Context<Self>) {
        let words = self.pop_rule.read(cx).value().trim().to_string();
        let Some(p) = self.pop.as_ref() else { return };
        let (col, kind) = (p.col, p.rule);
        let ticked: Option<BTreeSet<String>> = (!p.off.is_empty()).then(|| p.values.iter().flatten().map(|v| v.0.clone()).filter(|v| !p.off.contains(v)).collect());
        let comma = self.data.text().is_some_and(|d| query::Cells::comma(&d.table));
        let typed = rule(kind, &words, comma);
        match &mut self.data {
            Data::Text(d) => {
                let before = d.filters.clone();
                d.filters.retain(|f| f.col != col as usize);
                d.filters.extend(ticked.map(Rule::In).into_iter().chain(typed).map(|rule| Filter { col: col as usize, rule, on: true }));
                if d.filters == before {
                    return;
                }
                let (table, head, filters, rev) = (d.table.clone(), d.head, d.filters.clone(), d.table.rev());
                let asked = filters.clone();
                if d.table.rows() <= 20_000 {
                    d.refilter();
                    self.shown_again(cx);
                } else {
                    self.off(rev, cx, move || query::fits(&table, head as usize, &filters, false), move |this, fit, cx| {
                        if let Some(d) = this.data.text_mut().filter(|d| d.filters == asked) {
                            d.shown = (!asked.is_empty()).then(|| Arc::new((0..d.head).chain(fit).collect()));
                            d.turn += 1;
                        }
                        this.shown_again(cx);
                    });
                }
            }
            Data::Book(_) => {
                let name = gridcraft_core::col_to_letters(col);
                let params = if let Some(set) = ticked {
                    let blanks = set.contains("");
                    json!({"column": name, "values": set.into_iter().filter(|v| !v.is_empty()).collect::<Vec<_>>(), "blanks": blanks})
                } else if let Some(r) = typed {
                    let (op, value) = match r {
                        Rule::Contains(w) => ("=", format!("*{w}*")),
                        Rule::Lacks(w) => ("<>", format!("*{w}*")),
                        Rule::Is(w) => ("=", w),
                        Rule::IsNot(w) => ("<>", w),
                        Rule::Begins(w) => ("=", format!("{w}*")),
                        Rule::Ends(w) => ("=", format!("*{w}")),
                        Rule::Over(_) => (">", words),
                        Rule::AtLeast(_) => (">=", words),
                        Rule::Under(_) => ("<", words),
                        Rule::AtMost(_) => ("<=", words),
                        Rule::Empty => ("=", String::new()),
                        _ => ("<>", String::new()),
                    };
                    json!({"column": name, "custom": {"op": op, "value": value}})
                } else {
                    json!({"column": name, "clear": true})
                };
                self.run("data.filterBy", params, cx);
            }
        }
        cx.notify();
    }

    /// Return in the card's find: the values found are the ones ticked, as Excel has it, and the card is done with.
    pub(super) fn pop_found(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let find = self.pop_find.read(cx).value().to_lowercase();
        if let Some(p) = self.pop.as_mut().filter(|_| !find.is_empty()) {
            let (on, off): (Vec<_>, Vec<_>) = p.values.iter().flatten().map(|v| v.0.clone()).partition(|v| v.to_lowercase().contains(&find));
            if on.is_empty() {
                return;
            }
            p.off = off.into_iter().collect();
            self.pop_apply(cx);
        }
        self.close_pop(cx);
        window.focus(&self.focus_handle(cx), cx);
    }

    fn shown_again(&mut self, cx: &mut Context<Self>) {
        let head = self.data.text().map_or(0, |d| d.head);
        self.sel = Sel::at(head, self.sel.active.1);
        self.keep_inside();
        self.at.set((self.at.get().0, 0.));
        self.after(cx);
    }

    pub(super) fn pop_rule_pick(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self.pop.as_mut() {
            p.rule = ix.min(RULES.len() - 1);
            if RULES[p.rule].1 {
                self.pop_rule.update(cx, |s, cx| s.focus(window, cx));
            }
        }
        self.pop_apply(cx);
    }

    /// The list of a column's values, while its card is out.
    pub(super) fn pop_scroller(&self) -> Option<gpui::ScrollHandle> {
        self.pop.as_ref().map(|p| p.list.0.borrow().base_handle.clone())
    }

    pub(super) fn render_pop(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.pop.as_ref()?;
        let theme = cx.theme().clone();
        let (amount, moving) = crate::widgets::run(p.born, crate::widgets::MENU_IN);
        if moving {
            window.request_animation_frame();
        }
        let wash = theme.foreground.opacity(0.07);
        let line = |id: &'static str, icon: &'static str, words: &'static str| {
            h_flex().id(id).h(px(28.)).px(px(8.)).gap(px(8.)).rounded(px(6.)).lights(id, wash).cursor_pointer().child(gpui_component::Icon::default().path(icon).with_size(px(15.)).text_color(theme.muted_foreground)).child(t(words))
        };
        let find = self.pop_find.read(cx).value().to_lowercase();
        let rows: Rc<Vec<(String, usize, bool)>> = Rc::new(p.values.iter().flatten().filter(|v| find.is_empty() || v.0.to_lowercase().contains(&find)).map(|v| (v.0.clone(), v.1, !p.off.contains(&v.0))).collect());
        let all_on = rows.iter().all(|r| r.2);
        let any_on = rows.iter().any(|r| r.2);
        let tick = |on: bool, half: bool, theme: &gpui_component::Theme| {
            div()
                .flex_shrink_0()
                .size(px(14.))
                .rounded(px(4.))
                .border_1()
                .border_color(if on || half { theme.primary } else { theme.muted_foreground.opacity(0.5) })
                .when(on || half, |d| d.bg(theme.primary))
                .flex()
                .items_center()
                .justify_center()
                .child(gpui_component::Icon::default().path(if half && !on { "icons/minus.svg" } else { "icons/check.svg" }).with_size(px(10.)).text_color(if on || half { theme.primary_foreground } else { gpui::transparent_black() }))
        };
        let shown = rows.len();
        let (list_rows, entity) = (rows.clone(), cx.entity().downgrade());
        let list = uniform_list("sheet-values", shown, {
            let theme = theme.clone();
            move |range, _, _| {
                range
                    .map(|ix| {
                        let (words, n, on) = list_rows[ix].clone();
                        let (entity, value) = (entity.clone(), words.clone());
                        let empty = words.trim().is_empty();
                        h_flex()
                            .id(("sheet-value", ix))
                            .h(px(26.))
                            .w_full()
                            .px(px(8.))
                            .gap(px(8.))
                            .rounded(px(6.))
                            .lights(format!("sheet-value-{ix}"), wash)
                            .cursor_pointer()
                            .child(tick(on, false, &theme))
                            .child(div().flex_1().min_w_0().truncate().when(empty, |d| d.text_color(theme.muted_foreground)).child(if empty { t("Empty").to_string() } else { words.replace('\n', " ") }))
                            .child(div().flex_shrink_0().text_size(px(11.)).text_color(theme.muted_foreground).child(crate::i18n::thousands(n)))
                            .on_click(move |_, window, cx| {
                                crate::widgets::swallow_click(window, cx);
                                let _ = entity.update(cx, |this, cx| {
                                    if let Some(p) = this.pop.as_mut() {
                                        if !p.off.remove(&value) {
                                            p.off.insert(value.clone());
                                        }
                                    }
                                    this.pop_apply(cx);
                                });
                            })
                            .into_any_element()
                    })
                    .collect::<Vec<_>>()
            }
        })
        .track_scroll(&p.list)
        .h(px((shown.min(9) as f32 * 26.).max(26.)));
        let typed = RULES[p.rule].1;
        let rest = theme.border;
        let card = v_flex()
            .w(px(268.))
            .p(px(6.))
            .gap(px(2.))
            .rounded(px(10.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow(crate::widgets::float_shadow(&theme))
            .opacity(amount)
            .text_size(px(12.5))
            .text_color(theme.foreground)
            .child(line("pop-up", "icons/sort-ascending.svg", phrase("Sort Ascending")).on_click(cx.listener(|this, _, window, cx| this.pop_sort(false, window, cx))))
            .child(line("pop-down", "icons/sort-descending.svg", phrase("Sort Descending")).on_click(cx.listener(|this, _, window, cx| this.pop_sort(true, window, cx))))
            .child(div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(rest))
            .child(
                h_flex()
                    .gap(px(6.))
                    .px(px(4.))
                    .child(
                        h_flex()
                            .id("pop-rule")
                            .relative()
                            .flex_shrink_0()
                            .when(!typed, |d| d.flex_1())
                            .max_w(px(150.))
                            .h(px(26.))
                            .px(px(8.))
                            .gap(px(4.))
                            .rounded(px(7.))
                            .border_1()
                            .border_color(rest)
                            .lights("pop-rule", wash)
                            .cursor_pointer()
                            .child(crate::widgets::anchor(&self.anchors, "pop-rule"))
                            .child(div().min_w_0().truncate().child(t(RULES[p.rule].0)))
                            .child(gpui_component::Icon::default().path("icons/chevron-down.svg").with_size(px(11.)).text_color(theme.muted_foreground))
                            .on_click(cx.listener(|this, _, window, cx| {
                                crate::widgets::swallow_click(window, cx);
                                let now = this.pop.as_ref().map_or(0, |p| p.rule);
                                let list = RULES.iter().enumerate().map(|(ix, (words, _))| Entry::Choice { id: format!("rule-{ix}").into(), icon: "icons/filter.svg", label: t(words).into(), picture: false, chosen: ix == now }).collect();
                                let Some(under) = this.anchors.borrow().get("pop-rule").copied() else { return };
                                this.menus.show_under("sheet-rule", under, list);
                                cx.notify();
                            })),
                    )
                    .when(typed, |d| d.child(div().flex_1().min_w_0().child(Input::new(&self.pop_rule).small().focus_bordered(false)))),
            )
            .child(div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(rest))
            .child(div().px(px(4.)).pb(px(2.)).child(Input::new(&self.pop_find).small().focus_bordered(false).prefix(gpui_component::Icon::default().path("icons/search.svg").with_size(px(13.)).text_color(theme.muted_foreground))))
            .child(
                h_flex()
                    .id("pop-all")
                    .h(px(26.))
                    .px(px(8.))
                    .gap(px(8.))
                    .rounded(px(6.))
                    .lights("pop-all", wash)
                    .cursor_pointer()
                    .child(tick(all_on && shown > 0, any_on, &theme))
                    .child(t("All"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        crate::widgets::swallow_click(window, cx);
                        if let Some(p) = this.pop.as_mut() {
                            for (v, ..) in rows.iter() {
                                if all_on { p.off.insert(v.clone()) } else { p.off.remove(v) };
                            }
                        }
                        this.pop_apply(cx);
                    })),
            )
            .child(list)
            .child(div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(rest))
            .child(line("pop-clear", "icons/filter-off.svg", phrase("Clear Filter")).on_click(cx.listener(|this, _, window, cx| {
                crate::widgets::swallow_click(window, cx);
                if let Some(p) = this.pop.as_mut() {
                    p.off.clear();
                    p.rule = 0;
                }
                this.pop_rule.update(cx, |s, cx| s.set_value("", window, cx));
                this.pop_apply(cx);
                this.close_pop(cx);
                window.focus(&this.focus_handle(cx), cx);
            })));
        let at = p.at;
        Some(self.floating("sheet-pop", at, card.into_any_element(), cx))
    }

    fn pop_sort(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        crate::widgets::swallow_click(window, cx);
        let Some(col) = self.pop.as_ref().map(|p| p.col) else { return };
        self.close_pop(cx);
        window.focus(&self.focus_handle(cx), cx);
        self.sel = Sel::at(self.sel.active.0, col);
        self.sort(down, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{read_custom, read_rule, rule, RULES};

    #[test]
    fn a_rule_reads_back_as_it_was_set() {
        for ix in 0..RULES.len() {
            let made = rule(ix, "12", false).unwrap();
            let (back, words) = read_rule(&made, false).unwrap();
            assert_eq!(back, ix);
            assert_eq!(words, if RULES[ix].1 { "12" } else { "" });
        }
        let custom = [("=", "*ab*"), ("<>", "*ab*"), ("=", "ab"), ("<>", "ab"), ("=", "ab*"), ("=", "*ab"), (">", "3"), (">=", "3"), ("<", "3"), ("<=", "3"), ("=", ""), ("<>", "")];
        for (ix, (op, value)) in custom.into_iter().enumerate() {
            assert_eq!(read_custom(op, value), (ix, value.trim_matches('*').to_string()), "{op}{value}");
        }
        assert_eq!(rule(6, "twelve", false), None);
        assert_eq!(rule(0, "", false), None);
        assert_eq!(read_rule(&rule(6, "1.012,5", true).unwrap(), true), Some((6, "1012,5".into())));
    }
}
