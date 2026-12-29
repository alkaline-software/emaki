//! Finding in the grid: a small card over its corner, every cell that has
//! the words marked, and putting others in their place.

use file_core::table::query::{self, Find};

use super::data::BookCells;
use super::*;
use crate::i18n::phrase;

pub(super) struct FindBar {
    open: bool,
    with_open: bool,
    words: Entity<InputState>,
    with: Entity<InputState>,
    how: Find,
    /// The cells found, by the table's own rows.
    hits: Vec<(u32, u32)>,
    at: usize,
    asked: u64,
    /// Go to the first of them once they are known.
    go: bool,
}

impl FindBar {
    pub(super) fn new(window: &mut Window, cx: &mut Context<SheetPane>, subs: &mut Vec<Subscription>) -> Self {
        let words = cx.new(|cx| InputState::new(window, cx).placeholder(t("Find")));
        let with = cx.new(|cx| InputState::new(window, cx).placeholder(t("Replace")));
        subs.push(cx.subscribe_in(&words, window, |this, _, ev: &InputEvent, _, cx| match ev {
            InputEvent::Change => {
                this.find.go = true;
                this.find_again(cx);
            }
            InputEvent::PressEnter { shift, .. } => this.find_step(if *shift { -1 } else { 1 }, cx),
            _ => {}
        }));
        subs.push(cx.subscribe_in(&with, window, |this, _, ev: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.replace(false, cx);
            }
        }));
        FindBar { open: false, with_open: false, words, with, how: Find::default(), hits: Vec::new(), at: 0, asked: 0, go: false }
    }
}

impl SheetPane {
    /// ⌘F, and ⌥⌘F with the row that replaces.
    pub fn find_open(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.commit(None, window, cx) {
            return;
        }
        self.find.open = true;
        self.find.with_open |= replace;
        self.find.words.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        self.find_again(cx);
        cx.notify();
    }

    /// A press on a Find or a Replace button: the find out, or, out already,
    /// away. Replace with the find out and no replace row puts the row out.
    pub(crate) fn find_turn(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.open && (!replace || self.find.with_open) {
            self.find_close(window, cx);
        } else {
            self.find_open(replace, window, cx);
        }
    }

    pub(crate) fn replacing(&self) -> bool {
        self.find.open && self.find.with_open
    }

    /// Whether the keyboard is in the find.
    pub(crate) fn find_held(&self, window: &Window, cx: &App) -> bool {
        [&self.find.words, &self.find.with].iter().any(|f| f.read(cx).focus_handle(cx).is_focused(window))
    }

    /// What the chosen cell says is what is looked for.
    pub(super) fn find_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.data.says(self.sel.active.0, self.sel.active.1);
        self.find.words.update(cx, |s, cx| s.set_value(words, window, cx));
        self.find.open = true;
        self.find_again(cx);
    }

    pub(crate) fn finding(&self) -> bool {
        self.find.open
    }

    pub(crate) fn find_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = false;
        self.find.hits.clear();
        window.focus(&self.focus_handle(cx), cx);
        cx.notify();
    }

    /// The find's own keys. Whether this was one.
    pub(super) fn find_key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.find.open {
            return false;
        }
        let m = k.modifiers;
        let here = [&self.find.words, &self.find.with].iter().any(|f| f.read(cx).focus_handle(cx).is_focused(window));
        let grid = self.focus_handle(cx).is_focused(window);
        match k.key.as_str() {
            "escape" if here || (grid && self.edit.is_none() && self.copied.is_none()) => self.find_close(window, cx),
            "g" if m.secondary(cx) && (here || grid) => self.find_step(if m.shift { -1 } else { 1 }, cx),
            _ => return false,
        }
        true
    }

    /// Looked for again, after the words, how or the cells changed.
    pub(super) fn find_again(&mut self, cx: &mut Context<Self>) {
        if !self.find.open {
            return;
        }
        self.find.how.words = self.find.words.read(cx).value().to_string();
        self.find.asked += 1;
        let asked = self.find.asked;
        let Some(re) = self.find.how.ready() else {
            self.find.hits.clear();
            cx.notify();
            return;
        };
        let work: Box<dyn FnOnce() -> Vec<(u32, u32)> + Send> = match &self.data {
            Data::Text(d) => {
                let (table, shown) = (d.table.clone(), d.shown.clone());
                // A match in a hidden column could not be gone to.
                let unseen: std::collections::HashSet<u32> = d.cols.iter().filter(|(_, i)| i.hidden).map(|(c, _)| *c).collect();
                Box::new(move || {
                    let rows: Vec<u32> = shown.map_or_else(|| (0..table.rows() as u32).collect(), |s| s.to_vec());
                    let cols = table.cols();
                    let mut hits = query::found(&table, &rows, 0..cols, &re);
                    hits.retain(|h| !unseen.contains(&h.1));
                    hits
                })
            }
            Data::Book(b) => {
                let used = b.used();
                let (cells, sheet) = (BookCells(b.wb().clone(), b.ix(), used.0, used.1), b.ix());
                let wb = b.wb().clone();
                Box::new(move || {
                    let rows: Vec<u32> = (0..used.0).filter(|r| wb.sheet(sheet).is_some_and(|s| !s.is_row_hidden(*r))).collect();
                    let mut hits = query::found(&cells, &rows, 0..used.1 as usize, &re);
                    hits.retain(|h| wb.sheet(sheet).is_some_and(|s| !s.is_col_hidden(h.1)));
                    hits
                })
            }
        };
        let job = cx.background_executor().spawn(async move { std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_default() });
        cx.spawn(async move |this, cx| {
            let hits = job.await;
            let _ = this.update(cx, |this, cx| {
                if this.find.asked != asked {
                    return;
                }
                // The one at the chosen cell or the first after it.
                let here = (this.own_row(this.sel.active.0), this.sel.active.1);
                this.find.at = hits.partition_point(|h| *h < here);
                if this.find.at == hits.len() {
                    this.find.at = 0;
                }
                this.find.hits = hits;
                if std::mem::take(&mut this.find.go) {
                    this.find_show(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The table's row a row of the grid is.
    fn own_row(&self, r: u32) -> u32 {
        self.data.text().map_or(r, |d| d.row(r).min(u32::MAX as usize) as u32)
    }

    fn find_show(&mut self, cx: &mut Context<Self>) {
        let Some(&(row, c)) = self.find.hits.get(self.find.at) else { return };
        let r = match self.data.text().and_then(|d| d.shown.as_ref()) {
            Some(shown) => shown.partition_point(|r| *r < row) as u32,
            None => row,
        };
        self.sel = Sel::at(r, c);
        self.keep_inside();
        self.look_at((r, c));
        self.side_again();
        cx.notify();
    }

    pub fn find_step(&mut self, by: i64, cx: &mut Context<Self>) {
        let n = self.find.hits.len() as i64;
        if n == 0 {
            return;
        }
        // From the chosen cell, wherever it has gone since.
        let here = (self.own_row(self.sel.active.0), self.sel.active.1);
        let on = self.find.hits.binary_search(&here);
        let at = match (on, by > 0) {
            (Ok(i), _) => i as i64 + by,
            (Err(i), true) => i as i64,
            (Err(i), false) => i as i64 - 1,
        };
        self.find.at = at.rem_euclid(n) as usize;
        self.find_show(cx);
    }

    /// The cells in view that were found.
    pub(super) fn found_in(&self, rows: &std::ops::Range<u32>, cols: &std::ops::Range<u32>) -> Vec<(u32, u32)> {
        if !self.find.open || self.find.hits.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for r in rows.clone() {
            let own = self.own_row(r);
            let from = self.find.hits.partition_point(|h| h.0 < own);
            out.extend(self.find.hits[from..].iter().take_while(|h| h.0 == own).filter(|h| cols.contains(&h.1)).map(|h| (r, h.1)));
        }
        out
    }

    /// Other words put where those found are: in the chosen cell, or in
    /// every one as one step.
    pub(super) fn replace(&mut self, all: bool, cx: &mut Context<Self>) {
        let Some(re) = self.find.how.ready() else { return };
        let with = self.find.with.read(cx).value().to_string();
        let plain = !self.find.how.regex;
        let hits: Vec<(u32, u32)> = if all {
            self.find.hits.clone()
        } else {
            let here = (self.own_row(self.sel.active.0), self.sel.active.1);
            if self.find.hits.binary_search(&here).is_err() {
                return self.find_step(1, cx);
            }
            vec![here]
        };
        let mut cells = Vec::new();
        for (row, c) in hits {
            let r = match self.data.text().and_then(|d| d.shown.as_ref()) {
                Some(shown) => shown.partition_point(|r| *r < row) as u32,
                None => row,
            };
            let was = self.data.holds(r, c);
            let now = if plain { re.replace_all(&was, regex::NoExpand(&with)) } else { re.replace_all(&was, with.as_str()) };
            if now != was.as_str() {
                cells.push((r, c, now.into_owned()));
            }
        }
        let n = cells.len();
        self.put(cells, cx);
        if all {
            self.tell(super::strip::many(n, phrase("{n} cell changed."), phrase("{n} cells changed.")), cx);
        } else {
            self.find.go = false;
            self.find_step(1, cx);
        }
    }

    pub(super) fn render_find(&self, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.find.open {
            return None;
        }
        let button = |id: &'static str, icon: &'static str, tip: &'static str, on: bool, live: bool| crate::widgets::card_button(id, icon, t(tip), on, live, theme);
        let (n, at) = (self.find.hits.len(), self.find.at);
        let empty = self.find.how.words.is_empty();
        let bad = !empty && self.find.how.ready().is_none();
        let figure = if empty || bad { String::new() } else if n == 0 { "0".into() } else { format!("{} / {}", crate::i18n::thousands(at + 1), crate::i18n::thousands(n)) };
        let (field, apart) = crate::widgets::find_field(f32::from(self.frame.get().size.width), 4, 3);
        let mut options = vec![button("sheet-find-case", "icons/case-sensitive.svg", phrase("Match Case"), self.find.how.case, true).on_click(cx.listener(|this, _, _, cx| {
                this.find.how.case = !this.find.how.case;
                this.find_again(cx);
                cx.notify();
            })).into_any_element(), button("sheet-find-whole", "icons/whole-word.svg", phrase("Whole Cell"), self.find.how.whole, true).on_click(cx.listener(|this, _, _, cx| {
                this.find.how.whole = !this.find.how.whole;
                this.find_again(cx);
                cx.notify();
            })).into_any_element(), button("sheet-find-regex", "icons/regex.svg", phrase("Regular Expression"), self.find.how.regex, true).on_click(cx.listener(|this, _, _, cx| {
                this.find.how.regex = !this.find.how.regex;
                this.find_again(cx);
                cx.notify();
            })).into_any_element()];
        let top = h_flex()
            .gap(px(2.))
            .child(button("sheet-find-more", if self.find.with_open { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" }, phrase("Replace"), false, true).on_click(cx.listener(|this, _, _, cx| {
                this.find.with_open = !this.find.with_open;
                cx.notify();
            })))
            .child(div().w(px(field)).child(crate::widgets::find_input(&self.find.words).when(bad, |d| d.text_color(theme.danger)).suffix(div().pl(px(6.)).text_size(px(crate::touch::by(11., 13.))).text_color(theme.muted_foreground).child(figure))))
            .children(if apart { Vec::new() } else { std::mem::take(&mut options) })
            .child(button("sheet-find-up", "icons/chevron-up.svg", phrase("Previous (⇧⌘G)"), false, n > 0).on_click(cx.listener(|this, _, _, cx| this.find_step(-1, cx))))
            .child(button("sheet-find-down", "icons/chevron-down.svg", phrase("Next (⌘G)"), false, n > 0).on_click(cx.listener(|this, _, _, cx| this.find_step(1, cx))))
            .child(button("sheet-find-close", "icons/close.svg", phrase("Close"), false, true).on_click(cx.listener(|this, _, window, cx| this.find_close(window, cx))));
        let under = self.find.with_open.then(|| {
            h_flex()
                .gap(px(2.))
                .pl(px(crate::widgets::FIND_STEP))
                .child(div().w(px(field)).child(crate::widgets::find_input(&self.find.with)))
                .child(button("sheet-replace", "icons/replace.svg", phrase("Replace"), false, n > 0).on_click(cx.listener(|this, _, _, cx| this.replace(false, cx))))
                .child(button("sheet-replace-all", "icons/replace-all.svg", phrase("Replace All"), false, n > 0).on_click(cx.listener(|this, _, window, cx| {
                    this.replace(true, cx);
                    // ⌘Z after it is for the cells.
                    window.focus(&this.focus_handle(cx), cx);
                })))
        });
        Some(
            crate::widgets::find_card("sheet-find", if self.data.book().is_some_and(|b| !b.sheet().show_headings) { 8. } else { HEAD_H + 8. }, theme)
                .child(top)
                .children(crate::widgets::find_options(apart, crate::widgets::FIND_STEP, options))
                .children(under)
                .into_any_element(),
        )
    }
}
