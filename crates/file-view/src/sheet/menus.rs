//! The grid's menus, and the one place every choice in them, every tool and
//! every key comes to (`menu_act`).

use file_core::table::export::{self, As};
use file_core::table::ops::Transform;
use file_core::table::query;
use serde_json::json;

use super::data::a1;
use super::*;
use crate::i18n::phrase;
use crate::menu::Entry;

/// One thing asked with a field: what it is for, and where it stands.
pub(super) struct Ask {
    pub(super) kind: AskFor,
    at: Point<Pixels>,
    born: Instant,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum AskFor {
    /// Cut the cells apart where this stands.
    Split,
    /// Put them together with this between.
    Join,
    /// A sheet's name.
    Rename(usize),
}

/// How much of the room rows and columns that stay in view may take.
const MOST_HELD: f64 = 0.8;

const TRANSFORMS: [(&str, &str, Transform); 14] = [
    (phrase("UPPER CASE"), "text-upper", Transform::Upper),
    (phrase("lower case"), "text-lower", Transform::Lower),
    (phrase("Capitalize Words"), "text-words", Transform::Words),
    (phrase("Capitalize sentences"), "text-sentences", Transform::Sentences),
    (phrase("Trim Spaces"), "text-trim", Transform::Trim),
    (phrase("Tidy Spaces"), "text-tidy", Transform::Tidy),
    (phrase("Put on One Line"), "text-oneline", Transform::OneLine),
    (phrase("Remove Accents"), "text-plain", Transform::Plain),
    (phrase("Encode as URL"), "text-urlenc", Transform::UrlEncode),
    (phrase("Decode from URL"), "text-urldec", Transform::UrlDecode),
    (phrase("Escape HTML"), "text-htmlesc", Transform::HtmlEscape),
    (phrase("Unescape HTML"), "text-htmlun", Transform::HtmlUnescape),
    (phrase("Indent JSON"), "text-json", Transform::JsonPretty),
    (phrase("Compact JSON"), "text-jsonmin", Transform::JsonMinify),
];

fn choice(id: &'static str, icon: &'static str, label: &'static str) -> Entry {
    Entry::choice(id, icon, t(label))
}

impl SheetPane {
    pub(super) fn right_press(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.refers() {
            return;
        }
        cx.stop_propagation();
        window.prevent_default();
        self.close_pop(cx);
        let away = self.away();
        if !self.commit(None, window, cx) || away {
            return;
        }
        window.focus(&self.focus_handle(cx), cx);
        // With a control in the hand it is put away; else one is chosen by it.
        if self.draw_off(cx) {
            return;
        }
        self.controls.reach = true;
        let hit = self.hit_at(e.position);
        self.controls.reach = false;
        let entries = match hit {
            Hit::Object(o) => {
                // Pressed among several that are chosen, it is about them all.
                if !self.chosen_objects().contains(&o) {
                    self.choose_object(Some(o), cx);
                }
                self.controls.within = self.part_at(o, e.position);
                self.object_menu()
            }
            Hit::Hand(_) => self.object_menu(),
            Hit::Cell(r, c) | Hit::Edge(r, c) | Hit::Filter(r, c) | Hit::Tick(r, c) | Hit::Fold(r, c) => {
                self.choose_object(None, cx);
                // A press on what is chosen is about all of it; elsewhere
                // it chooses.
                if !self.sel.has(r, c) {
                    self.sel = Sel::at(r, c);
                }
                // A mark's corrections stand before what else there is to
                // do there.
                let mut rows = self.mark_entries((r, c), e.position);
                if !rows.is_empty() {
                    rows.push(Entry::Rule);
                }
                rows.extend(self.pivot_rows());
                rows.extend(self.cell_menu());
                rows
            }
            Hit::Col(c) | Hit::ColEdge(c) => {
                if !self.sel.ranges.iter().any(|g| g.cols() && (g.c0..=g.c1).contains(&c)) {
                    self.select_line(true, c, false, cx);
                }
                self.line_menu(true)
            }
            Hit::Row(r) | Hit::RowEdge(r) => {
                if !self.sel.ranges.iter().any(|g| g.rows() && (g.r0..=g.r1).contains(&r)) {
                    self.select_line(false, r, false, cx);
                }
                self.line_menu(false)
            }
            Hit::Corner => {
                self.select_all(cx);
                self.cell_menu()
            }
            _ => return,
        };
        self.menu_at = e.position;
        self.menus.show("sheet", e.position, entries);
        cx.notify();
    }

    fn clip_menu(&self) -> Vec<Entry> {
        let mut out = vec![choice("cut", "icons/scissors.svg", phrase("Cut")), choice("copy", "icons/copy.svg", phrase("Copy"))];
        if self.data.text().is_some_and(|d| d.head > 0) && !self.sel.ranges.iter().all(|g| g.r0 == 0) {
            out.push(choice("copy-head", "icons/copy-plus.svg", phrase("Copy with Headers")));
        }
        out.push(choice("copy-as", "icons/markdown.svg", phrase("Copy As…")));
        out.push(choice("paste", "icons/clipboard.svg", phrase("Paste")));
        if self.data.book().is_some() {
            out.push(choice("paste-plain", "icons/clipboard-text.svg", phrase("Paste Values")));
        }
        out
    }

    fn cell_menu(&self) -> Vec<Entry> {
        let mut out = self.clip_menu();
        if self.link_at(self.sel.active).is_some() {
            out.push(choice("link-open", "icons/external-link.svg", phrase("Open Link")));
        }
        out.push(Entry::Rule);
        out.extend([
            choice("row-above", "icons/row-insert-top.svg", phrase("Insert Row Above")),
            choice("row-below", "icons/row-insert-bottom.svg", phrase("Insert Row Below")),
            choice("col-left", "icons/column-insert-left.svg", phrase("Insert Column Left")),
            choice("col-right", "icons/column-insert-right.svg", phrase("Insert Column Right")),
            choice("rows-out", "icons/row-remove.svg", phrase("Delete Row")),
            choice("cols-out", "icons/column-remove.svg", phrase("Delete Column")),
            Entry::Rule,
            choice("sort-up", "icons/sort-ascending.svg", phrase("Sort Ascending")),
            choice("sort-down", "icons/sort-descending.svg", phrase("Sort Descending")),
        ]);
        if self.data.book().is_none() {
            out.push(choice("filter", "icons/filter.svg", phrase("Filter…")));
        }
        out.push(Entry::Rule);
        if self.data.book().is_some() {
            out.push(choice("format", "icons/number-123.svg", phrase("Number Format…")));
            out.push(choice("merge", "icons/merge-cells.svg", phrase("Merge Cells")));
            out.push(choice("freeze", "icons/snowflake.svg", if self.data.book().is_some_and(|b| b.sheet().freeze.is_some()) { phrase("Unfreeze Panes") } else { phrase("Freeze Panes") }));
        }
        out.push(choice("text", "icons/letter-case.svg", phrase("Change Text…")));
        out.push(choice("clear", "icons/eraser.svg", phrase("Clear")));
        out
    }

    fn line_menu(&self, col: bool) -> Vec<Entry> {
        let mut out = self.clip_menu();
        out.push(Entry::Rule);
        if col {
            out.extend([
                choice("col-left", "icons/column-insert-left.svg", phrase("Insert Column Left")),
                choice("col-right", "icons/column-insert-right.svg", phrase("Insert Column Right")),
                choice("cols-twice", "icons/copy-plus.svg", phrase("Duplicate Column")),
                choice("cols-out", "icons/column-remove.svg", phrase("Delete Column")),
                Entry::Rule,
                choice("sort-up", "icons/sort-ascending.svg", phrase("Sort Ascending")),
                choice("sort-down", "icons/sort-descending.svg", phrase("Sort Descending")),
            ]);
            if self.data.text().is_some() {
                out.push(choice("filter", "icons/filter.svg", phrase("Filter…")));
                out.push(Entry::Rule);
                out.push(choice("split", "icons/arrows-split.svg", phrase("Split Column…")));
                if self.lines(true).len() > 1 {
                    out.push(choice("join", "icons/arrows-join.svg", phrase("Merge Columns…")));
                }
            }
            out.push(Entry::Rule);
            out.push(choice("fit", "icons/arrow-autofit-width.svg", phrase("AutoFit Column Width")));
            out.push(choice("cols-hide", "icons/eye-off.svg", phrase("Hide Columns")));
            if self.hidden(true) {
                out.push(choice("cols-show", "icons/eye.svg", phrase("Unhide Columns")));
            }
        } else {
            out.extend([
                choice("row-above", "icons/row-insert-top.svg", phrase("Insert Row Above")),
                choice("row-below", "icons/row-insert-bottom.svg", phrase("Insert Row Below")),
                choice("rows-twice", "icons/copy-plus.svg", phrase("Duplicate Row")),
                choice("rows-out", "icons/row-remove.svg", phrase("Delete Row")),
            ]);
            if self.data.book().is_some() {
                out.push(Entry::Rule);
                out.push(choice("rows-hide", "icons/eye-off.svg", phrase("Hide Rows")));
                if self.hidden(false) {
                    out.push(choice("rows-show", "icons/eye.svg", phrase("Unhide Rows")));
                }
            }
        }
        out.push(choice("clear", "icons/eraser.svg", phrase("Clear")));
        out
    }

    fn hidden(&self, col: bool) -> bool {
        match &self.data {
            Data::Text(d) => col && d.cols.values().any(|i| i.hidden),
            Data::Book(b) => if col { &b.sheet().cols } else { &b.sheet().rows }.values().any(|i| i.hidden),
        }
    }

    /// A menu that another choice opens, where that one stood.
    fn second(&mut self, entries: Vec<Entry>, cx: &mut Context<Self>) {
        self.menus.show("sheet", self.menu_at, entries);
        cx.notify();
    }

    /// The one open, or going.
    pub fn over(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pick = Rc::new(|this: &mut Self, what: &'static str, id: SharedString, window: &mut Window, cx: &mut Context<Self>| {
            this.menus.close(cx);
            if what == "sheet-rule" {
                let ix = id.strip_prefix("rule-").and_then(|i| i.parse().ok()).unwrap_or(0);
                return this.pop_rule_pick(ix, window, cx);
            }
            if what == "sheet-form" {
                return this.form_picked(&id, window, cx);
            }
            if !this.tool_menu(what, &id, window, cx) {
                this.menu_act(&id, window, cx);
            }
        });
        let close = Rc::new(|this: &mut Self, cx: &mut Context<Self>| {
            this.menus.close(cx);
            cx.notify();
        });
        let mut out: Vec<AnyElement> = self.render_pop(window, cx).into_iter().collect();
        out.extend(self.render_ask(window, cx));
        out.extend(self.render_form(window, cx));
        out.push(self.picker.clone().into_any_element());
        out.extend(crate::ink::card(self, cx).0);
        out.extend(self.thing_cards());
        // Over what else stands over the window (a filter's card, a comment's),
        // which is drawn after all that is not deferred.
        out.extend(self.menus.render(pick, close, cx).map(|m| deferred(m).with_priority(2).into_any_element()));
        out.extend(crate::asking::render(self, window, cx));
        out
    }

    /// What of it stands over the window, said to the window's router.
    pub(crate) fn name_over(&self, scrollers: &crate::scroll::Scrollers, cx: &App) {
        // While a field waits for a cell the sheet is scrolled to it as ever.
        if self.is_over(cx) && !self.refers() {
            scrollers.over();
        }
        self.menus.name(scrollers);
        self.picker.read(cx).name(scrollers);
        self.things_name(scrollers, cx);
        for list in [self.pop_scroller(), self.form_scroller()].into_iter().flatten() {
            scrollers.name_over(&list);
        }
    }

    /// Whether anything of its own is open over the window.
    pub fn is_over(&self, cx: &App) -> bool {
        self.menus.open.is_some() || self.pop.is_some() || self.ask.is_some() || self.asked.is_some() || self.form.is_some() || self.picker.read(cx).out().is_some() || crate::ink::card(self, cx).1 || self.thing_card_out(cx)
    }

    pub(super) fn close_pop(&mut self, cx: &mut Context<Self>) {
        self.pop = None;
        self.ask = None;
        self.form = None;
        cx.notify();
    }

    /// Something said of the rows or columns a menu dropped from a tool
    /// stands under.
    pub(super) fn drop_under(&mut self, id: &'static str, entries: Vec<Entry>, cx: &mut Context<Self>) {
        let Some(under) = self.anchors.borrow().get(id).copied() else { return };
        self.menu_at = point(under.left(), under.bottom() + px(4.));
        self.menus.show_under("sheet", under, entries);
        cx.notify();
    }

    pub(super) fn menu_act(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.proof_act(id, window, cx) {
            return;
        }
        // A key or the app's own menu, while words are being written: they
        // are the field's.
        let field = self.focus_handle(cx);
        if matches!(id, "copy" | "cut" | "paste" | "all" | "undo" | "redo") {
            if self.edit.is_some() || !field.is_focused(window) && !self.menus.gone.as_ref().is_some_and(|(_, at)| at.elapsed().as_millis() < 50) && window.focused(cx).is_some_and(|f| f != field) {
                return;
            }
            cx.stop_propagation();
        }
        if self.edit.is_some() && !matches!(id, "undo" | "redo") && !self.commit(None, window, cx) {
            return;
        }
        // A chart, a picture or a shape is what is copied and cleared while
        // one is chosen.
        if let (Some(_), Some(act)) = (self.object, match id { "copy" => Some("copy"), "cut" => Some("cut"), "clear" => Some("out"), _ => None }) {
            return self.object_act(act, window, cx);
        }
        match id {
            "copy" => self.copy(false, false, cx),
            "copy-head" => self.copy(true, false, cx),
            "cut" => self.copy(false, true, cx),
            "paste" => self.paste(false, cx),
            "paste-plain" => self.paste(true, cx),
            "all" => self.select_more(cx),
            "undo" => self.turn_back(false, cx),
            "redo" => self.turn_back(true, cx),
            "clear" => self.clear(cx),
            "row-above" => self.insert(false, false, cx),
            "row-below" => self.insert(false, true, cx),
            "col-left" => self.insert(true, false, cx),
            "col-right" => self.insert(true, true, cx),
            "rows-out" => self.take_out(false, cx),
            "cols-out" => self.take_out(true, cx),
            "rows-twice" => self.twice(false, cx),
            "cols-twice" => self.twice(true, cx),
            "fill-down" => self.fill_in(true, cx),
            "fill-right" => self.fill_in(false, cx),
            "sort-up" => self.sort(false, cx),
            "sort-down" => self.sort(true, cx),
            "filter" => self.filter_tool(window, cx),
            "filter-off" => self.unfilter(cx),
            "fit" => {
                let lines = self.lines(true);
                if let Some(c) = lines.first() {
                    self.fit(true, *c, cx);
                }
            }
            "head" => {
                if let Some(d) = self.data.text_mut() {
                    d.head = u32::from(d.head == 0);
                    d.look_again();
                    d.refilter();
                }
                self.after(cx);
            }
            "repeated" => self.drop_repeated(cx),
            "transpose" => self.transpose(cx),
            "copy-as" => {
                let list = As::ALL.iter().filter(|a| **a != As::Tsv).map(|a| Entry::choice(format!("copy-as-{}", a.ext()), if *a == As::Markdown { "icons/markdown.svg" } else { "icons/code.svg" }, a.name())).collect();
                self.second(list, cx);
            }
            "text" => {
                let mut list: Vec<Entry> = Vec::new();
                for (ix, (label, id, _)) in TRANSFORMS.iter().enumerate() {
                    if matches!(ix, 4 | 8 | 12) {
                        list.push(Entry::Rule);
                    }
                    list.push(choice(id, if ix < 4 { "icons/case-sensitive.svg" } else if ix < 8 { "icons/eraser.svg" } else { "icons/code.svg" }, label));
                }
                self.second(list, cx);
            }
            "format" => self.second(super::tools::FORMATS.iter().map(|(words, icon, name)| crate::ribbon::row("home.numberFormat", json!({ "format": name }), icon, t(words))).collect(), cx),
            "split" | "join" => self.open_ask(if id == "split" { AskFor::Split } else { AskFor::Join }, window, cx),
            "cols-hide" | "cols-show" | "rows-hide" | "rows-show" => self.hide(id.starts_with("cols"), id.ends_with("hide"), cx),
            // -- a workbook's
            "bold" | "italic" | "underline" => {
                self.run(&format!("home.{id}"), json!({}), cx);
            }
            "strike" => {
                self.run("home.strikethrough", json!({}), cx);
            }
            "left" | "center" | "right" => {
                let mut name = id.to_string();
                name[..1].make_ascii_uppercase();
                self.run(&format!("home.align{name}"), json!({}), cx);
            }
            "wrap" => {
                self.run("home.wrapText", json!({}), cx);
            }
            "merge" => {
                let at = self.sel.active;
                let merged = self.data.book().is_some_and(|b| b.sheet().merge_at(gridcraft_core::CellRef::new(at.0, at.1)).is_some());
                self.run(if merged { "home.unmergeCells" } else { "home.mergeCenter" }, json!({}), cx);
            }
            "as-number" => self.number_format("Number", cx),
            "as-date" => self.number_format("Short Date", cx),
            "as-currency" => self.number_format("Currency", cx),
            "as-percent" => self.number_format("Percentage", cx),
            "comma" => {
                self.run("home.comma", json!({}), cx);
            }
            "decimal-more" => {
                self.run("home.increaseDecimal", json!({}), cx);
            }
            "decimal-less" => {
                self.run("home.decreaseDecimal", json!({}), cx);
            }
            "link-open" => self.follow_link(self.sel.active, cx),
            "sum" => self.sum(window, cx),
            "show-formulas" => {
                self.run("formulas.showFormulas", json!({}), cx);
            }
            "freeze" => {
                let on = self.data.book().is_some_and(|b| b.sheet().freeze.is_some());
                let at = self.sel.active;
                let geo = self.geo();
                let room = self.room(&geo);
                if on {
                    self.run("view.unfreezePanes", json!({}), cx);
                } else if at == (0, 0) {
                    self.run("view.freezeTopRow", json!({}), cx);
                } else if geo.x(at.1) > room.0 * MOST_HELD || geo.y(at.0) > room.1 * MOST_HELD {
                    // Nothing would be left to scroll.
                    return self.say(t("So many rows or columns do not fit in the window to stay in view."), cx);
                } else {
                    self.run("view.freezePanes", json!({"cell": gridcraft_core::CellRef::new(at.0, at.1).a1()}), cx);
                }
                // What is under them stays where it is.
                self.reveal(self.sel.active);
            }
            "sheet-add" => {
                let names = self.sheet_names();
                let ix = self.data.book().map(|b| b.ix()).unwrap_or(0);
                self.places.insert(ix, (self.sel.clone(), self.at.get()));
                self.run("home.insertSheet", json!({}), cx);
                self.named_again(&names);
                self.landed(cx);
            }
            id => self.more_act(id, window, cx),
        }
    }

    /// The choices that carry something in their name.
    fn more_act(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((.., how)) = TRANSFORMS.iter().find(|x| x.1 == id) {
            return self.transform(*how, cx);
        }
        if let Some(ext) = id.strip_prefix("copy-as-") {
            let Some(how) = As::ALL.into_iter().find(|a| a.ext() == ext) else { return };
            let cells = self.chosen(true);
            let table = file_core::table::Table::from_rows(cells.iter().map(|r| r.iter().map(String::as_str).collect()), ',');
            let (rows, cols): (Vec<u32>, Vec<usize>) = ((0..table.rows() as u32).collect(), (0..table.cols()).collect());
            let head = self.data.text().is_none_or(|d| d.head > 0);
            cx.write_to_clipboard(ClipboardItem::new_string(export::write(&table, &rows, &cols, head, how)));
        } else if let Some(sep) = id.strip_prefix("sep-") {
            let sep = match sep { "tab" => '\t', "semicolon" => ';', "bar" => '|', _ => ',' };
            self.reread(sep, cx);
        } else if id == "zoom-in" || id == "zoom-out" {
            self.zoom_step(if id == "zoom-in" { 1 } else { -1 }, cx);
        } else if let Some(p) = id.strip_prefix("zoom-").and_then(|s| s.parse::<f32>().ok()) {
            self.zoom_to(p / 100., None, cx);
        } else if id == "fit-page" {
            self.fit_page(cx);
        } else if let Some((what, ix)) = id.strip_prefix("tab-").and_then(|s| s.split_once('-')).and_then(|(w, ix)| Some((w.to_string(), ix.parse::<usize>().ok()?))) {
            let names = self.sheet_names();
            let here = self.data.book().map(|b| b.ix()).unwrap_or(0);
            self.places.insert(here, (self.sel.clone(), self.at.get()));
            match what.as_str() {
                "rename" => return self.open_ask(AskFor::Rename(ix), window, cx),
                "twice" => {
                    self.run("sheet.move", json!({"sheet": ix, "to": ix + 1, "copy": true}), cx);
                }
                "left" if ix > 0 => {
                    self.run("sheet.move", json!({"sheet": ix, "to": ix - 1}), cx);
                }
                "right" => {
                    self.run("sheet.move", json!({"sheet": ix, "to": ix + 1}), cx);
                }
                "hide" => {
                    self.run("sheet.hide", json!({ "sheet": ix }), cx);
                }
                "show" => {
                    self.run("sheet.unhide", json!({ "sheet": ix }), cx);
                }
                "out" => {
                    self.run("home.deleteSheet", json!({ "sheet": ix }), cx);
                }
                _ => {}
            }
            self.named_again(&names);
            // The same sheet in another place shows what it showed.
            let now = self.data.book().map(|b| b.ix()).unwrap_or(0);
            if self.places.contains_key(&now) { self.on_sheet(now, cx) } else { self.landed(cx) }
        }
    }

    /// On a sheet that has just come to be the one that shows.
    pub(super) fn landed(&mut self, cx: &mut Context<Self>) {
        self.at.set((0., 0.));
        self.take_selection();
        self.look_at(self.sel.active);
        self.after(cx);
    }

    fn number_format(&mut self, name: &str, cx: &mut Context<Self>) {
        self.run("home.numberFormat", json!({ "format": name }), cx);
    }

    /// What can be done to a sheet, from its tab.
    pub(super) fn tab_menu(&self, ix: usize) -> Vec<Entry> {
        let Some(b) = self.data.book() else { return Vec::new() };
        let sheets = &b.wb().sheets;
        let shown = sheets.iter().filter(|s| s.visibility == gridcraft_model::Visibility::Visible).count();
        let one = |id: String, icon: &'static str, label: &'static str| Entry::choice(id, icon, t(label));
        let mut out = vec![one(format!("tab-rename-{ix}"), "icons/pencil-simple.svg", phrase("Rename…")), one(format!("tab-twice-{ix}"), "icons/copy-plus.svg", phrase("Duplicate"))];
        if ix > 0 {
            out.push(one(format!("tab-left-{ix}"), "icons/arrow-left.svg", phrase("Move Left")));
        }
        if ix + 1 < sheets.len() {
            out.push(one(format!("tab-right-{ix}"), "icons/arrow-right.svg", phrase("Move Right")));
        }
        let hidden: Vec<_> = sheets.iter().enumerate().filter(|(_, s)| s.visibility != gridcraft_model::Visibility::Visible).collect();
        if shown > 1 {
            out.push(Entry::Rule);
            out.push(one(format!("tab-hide-{ix}"), "icons/eye-off.svg", phrase("Hide")));
            out.push(one(format!("tab-out-{ix}"), "icons/trash.svg", phrase("Delete Sheet")));
        }
        if !hidden.is_empty() {
            out.push(Entry::Rule);
            out.extend(hidden.into_iter().map(|(i, s)| Entry::choice(format!("tab-show-{i}"), "icons/eye.svg", tf("Show {name}", &[("name", &s.name)]))));
        }
        out
    }

    pub(super) fn link_at(&self, (r, c): (u32, u32)) -> Option<String> {
        Some(self.data.book()?.sheet().hyperlinks.get(&gridcraft_core::CellRef::new(r, c))?.target.clone())
    }

    /// Whether a point is on the words of a cell with a link. The rest of the
    /// cell is pressed to choose it.
    pub(super) fn on_link_words(&self, at: (u32, u32), p: Point<Pixels>) -> bool {
        self.link_at(at).is_some() && self.link_words.borrow().get(&at).is_some_and(|b| b.contains(&p))
    }

    /// The label over the words of the link under the pointer: its address, or
    /// the place in the workbook it goes to.
    pub(super) fn link_label(&self) -> Option<AnyElement> {
        let Hit::Cell(r, c) = self.hit else { return None };
        let to = self.link_over.then(|| self.link_at((r, c))).flatten()?;
        let at = *self.link_words.borrow().get(&(r, c))?;
        Some(crate::links::label(("sheet-link", ((r as usize) << 16) + c as usize), Bounds::new(at.origin - self.frame.get().origin, at.size), crate::links::said(to.trim_start_matches('#'))))
    }

    /// Where a cell's link goes: a place in the workbook, or an address the
    /// system opens.
    pub(super) fn follow_link(&mut self, at: (u32, u32), cx: &mut Context<Self>) {
        let Some(to) = self.link_at(at) else { return };
        let to = to.trim_start_matches('#');
        if ["http://", "https://", "mailto:"].iter().any(|s| to.to_ascii_lowercase().starts_with(s)) {
            return crate::sys::go(to, cx);
        }
        crate::ribbon::Ribbon::command(self, "edit.goTo", json!({ "reference": to }), cx);
    }

    /// A sum of the numbers beside the cell, or of those chosen.
    fn sum(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        let Some(g) = self.sel.last().within(self.data.filled()).filter(|g| self.sel.ranges.len() == 1 && g.r1 > g.r0) else {
            self.run("formulas.autoSum", json!({}), cx);
            return;
        };
        // Under the numbers chosen, in the first row with nothing in it
        // there: the engine writes in the next row whatever it holds.
        let adds: Vec<u32> = (g.c0..=g.c1).filter(|c| (g.r0..=g.r1).any(|r| query::number(&self.data.says(r, *c)).is_some())).collect();
        let last = (g.r0..=g.r1).rev().find(|r| adds.iter().any(|c| self.data.is_filled(*r, *c))).unwrap_or(g.r1);
        let Some(row) = (last + 1..gridcraft_core::MAX_ROWS).find(|r| adds.iter().all(|c| !self.data.is_filled(*r, *c))) else { return };
        let end = last.min(g.r1);
        let cells = adds.iter().map(|c| (row, *c, format!("=SUM({})", a1(Rg { r0: g.r0, c0: *c, r1: end, c1: *c })))).collect();
        self.far((row, g.c1));
        self.put(cells, cx);
        self.reveal((row, g.c0));
    }

    fn hide(&mut self, col: bool, on: bool, cx: &mut Context<Self>) {
        let lines = self.lines(col);
        match &mut self.data {
            Data::Text(d) => {
                if on {
                    let shown = (0..d.table.cols() as u32).filter(|c| !d.cols.get(c).is_some_and(|i| i.hidden)).count();
                    if lines.len() >= shown {
                        return;
                    }
                    for c in lines {
                        d.cols.entry(c).or_default().hidden = true;
                    }
                } else {
                    d.cols.values_mut().for_each(|i| i.hidden = false);
                }
                d.turn += 1;
            }
            Data::Book(_) => {
                let (list, key) = if on {
                    (super::edit::runs(&lines), if col { "cols" } else { "rows" })
                } else {
                    (vec![(0, if col { gridcraft_core::MAX_COLS - 1 } else { gridcraft_core::MAX_ROWS - 1 })], if col { "cols" } else { "rows" })
                };
                let name = gridcraft_core::col_to_letters;
                let words = list.iter().map(|(a, z)| if col { format!("{}:{}", name(*a), name(*z)) } else { format!("{}:{}", a + 1, z + 1) }).collect::<Vec<_>>().join(",");
                let id = match (col, on) {
                    (true, true) => "home.hideColumns",
                    (true, false) => "home.unhideColumns",
                    (false, true) => "home.hideRows",
                    (false, false) => "home.unhideRows",
                };
                self.run(id, json!({ key: words }), cx);
            }
        }
        self.after(cx);
    }

    /// The file's text cut by another separator, with nothing in it changed.
    fn reread(&mut self, sep: char, cx: &mut Context<Self>) {
        let Some(d) = self.data.text_mut() else { return };
        if d.table.sep() == sep {
            return;
        }
        let table = d.table.reread(sep);
        let coding = d.coding;
        *d = data::TextData::new(table, coding, None);
        self.sel = Sel::at(0, 0);
        self.keep_inside();
        self.at.set((0., 0.));
        self.after(cx);
    }

    /// Rows that say what a row over them says, taken out. With some
    /// columns chosen, what those say.
    fn drop_repeated(&mut self, cx: &mut Context<Self>) {
        if self.data.book().is_some() {
            self.run("data.removeDuplicates", json!({}), cx);
            return;
        }
        let chosen: Vec<usize> = if self.sel.ranges.iter().all(|g| g.cols()) { self.lines(true).into_iter().map(|c| c as usize).collect() } else { Vec::new() };
        let Some(d) = self.data.text() else { return };
        let cols = if chosen.is_empty() { (0..d.table.cols()).collect() } else { chosen };
        let (table, rows, rev) = (d.table.clone(), (d.head..d.table.rows() as u32).collect::<Vec<u32>>(), d.table.rev());
        self.off(rev, cx, move || query::repeated(&table, &rows, &cols), |this, gone, cx| {
            let n = gone.len();
            if let Some(d) = this.data.text_mut().filter(|_| n > 0) {
                d.table.delete_rows(&gone);
                d.look_again();
                d.refilter();
            }
            this.keep_inside();
            this.tell(if n == 0 { t("No duplicate rows found.").to_string() } else { crate::i18n::count(n, "{n} duplicate row removed.", "{n} duplicate rows removed.") }, cx);
            this.after(cx);
        });
    }

    fn transpose(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.data.text_mut() else { return };
        let (n, m) = (d.table.rows(), d.table.cols());
        if n > 16_384 {
            let words = t("A table of so many rows cannot have them for columns.");
            return self.say(words, cx);
        }
        let mut turned = vec![vec![String::new(); n]; m];
        for r in 0..n {
            for (c, cell) in d.table.row(r).into_iter().enumerate() {
                turned[c][r] = cell.into_owned();
            }
        }
        d.shift(|_| None, d.head, |t| t.replace_all(&turned));
        d.shown = None;
        d.look_again();
        self.sel = Sel::at(0, 0);
        self.at.set((0., 0.));
        self.after(cx);
    }

    // -- one thing asked

    pub(super) fn open_ask(&mut self, kind: AskFor, window: &mut Window, cx: &mut Context<Self>) {
        let words = match kind {
            AskFor::Split => ",".to_string(),
            AskFor::Join => " ".to_string(),
            AskFor::Rename(ix) => self.data.book().and_then(|b| b.wb().sheet(ix)).map(|s| s.name.clone()).unwrap_or_default(),
        };
        self.ask = Some(Ask { kind, at: self.menu_at, born: Instant::now() });
        self.ask_field.update(cx, |s, cx| {
            let end = words.len();
            s.set_value(words, window, cx);
            s.focus(window, cx);
            s.set_selected_range(0..end, cx);
        });
        cx.notify();
    }

    pub(super) fn ask_done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self.ask.take() else { return };
        let words = self.ask_field.read(cx).value().to_string();
        window.focus(&self.focus_handle(cx), cx);
        match ask.kind {
            AskFor::Rename(ix) => {
                if !words.trim().is_empty() {
                    self.run("sheet.rename", json!({"sheet": ix, "name": words.trim()}), cx);
                }
            }
            AskFor::Split if !words.is_empty() => self.split(&words, cx),
            AskFor::Join => self.join(&words, cx),
            AskFor::Split => {}
        }
        cx.notify();
    }

    /// The chosen column's cells cut where `at` stands in them, the parts
    /// after the first in new columns to its right.
    fn split(&mut self, at: &str, cx: &mut Context<Self>) {
        let col = self.sel.active.1 as usize;
        let Some(d) = self.data.text_mut() else { return };
        let parts: Vec<Vec<String>> = (0..d.table.rows()).map(|r| d.table.cell(r, col).split(at).map(|p| p.trim().to_string()).collect()).collect();
        let most = parts.iter().skip(d.head as usize).map(Vec::len).max().unwrap_or(1);
        if most < 2 {
            return self.say(tf("Nothing in this column has {what} in it.", &[("what", &format!("“{at}”"))]), cx);
        }
        let head = d.head as usize;
        let name = |r: usize, i: usize| if r < head && parts[r].len() < 2 && !parts[r][0].is_empty() { format!("{} {}", parts[r][0], i + 1) } else { parts[r].get(i).cloned().unwrap_or_default() };
        let (c, n) = (col as u32, most as u32 - 1);
        d.shift(|x| Some(if x > c { x + n } else { x }), d.head, |t| {
            t.together(|t| {
                let first = (0..parts.len()).map(|r| (r, col, name(r, 0))).collect();
                t.set(first);
                t.insert_cols(col + 1, most - 1, |r| (1..most).map(|i| name(r, i)).collect());
            })
        });
        d.look_again();
        d.refilter();
        self.sel.ranges = vec![Rg { r0: 0, r1: ALL, c0: c, c1: c + n }];
        self.after(cx);
    }

    /// The chosen columns put together in the first of them.
    fn join(&mut self, with: &str, cx: &mut Context<Self>) {
        let cols: Vec<usize> = self.lines(true).into_iter().map(|c| c as usize).collect();
        let Some(d) = self.data.text_mut().filter(|_| cols.len() > 1) else { return };
        let whole: Vec<(usize, usize, String)> = (0..d.table.rows()).map(|r| (r, cols[0], cols.iter().map(|c| d.table.cell(r, *c).into_owned()).filter(|c| !c.is_empty()).collect::<Vec<_>>().join(with))).collect();
        let gone: Vec<u32> = cols[1..].iter().map(|c| *c as u32).collect();
        d.shift(|c| gone.binary_search(&c).err().map(|before| c - before as u32), d.head, |t| {
            t.together(|t| {
                t.set(whole);
                t.delete_cols(&cols[1..]);
            })
        });
        // What the first of them said is not what it says.
        d.filters.retain(|f| f.col != cols[0]);
        d.look_again();
        d.refilter();
        let c = cols[0] as u32;
        d.measure(Some(&[c]));
        self.sel = Sel::at(self.sel.active.0, c);
        self.keep_inside();
        self.after(cx);
    }

    fn render_ask(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ask = self.ask.as_ref()?;
        let theme = cx.theme().clone();
        let label = match ask.kind {
            AskFor::Split => t("Split at"),
            AskFor::Join => t("Join with"),
            AskFor::Rename(_) => t("Name"),
        };
        let (amount, moving) = crate::widgets::run(ask.born, crate::widgets::MENU_IN);
        if moving {
            window.request_animation_frame();
        }
        let card = h_flex()
            .gap(px(8.))
            .p(px(8.))
            .pl(px(12.))
            .rounded(px(10.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border)
            .shadow(crate::widgets::float_shadow(&theme))
            .opacity(amount)
            .text_size(px(12.))
            .child(div().flex_shrink_0().text_color(theme.muted_foreground).child(label))
            .child(div().w(px(if matches!(ask.kind, AskFor::Rename(_)) { 180. } else { 84. })).child(Input::new(&self.ask_field).small().focus_bordered(false)));
        Some(self.floating("sheet-ask", ask.at, card.into_any_element(), cx))
    }

    /// A card over the window at a point, put away by a press beside it.
    pub(super) fn floating(&self, id: &'static str, at: Point<Pixels>, card: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        deferred(
            div()
                .id(id)
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                    this.close_pop(cx);
                    window.focus(&this.focus_handle(cx), cx);
                    window.prevent_default();
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(|this, _, _, cx| this.close_pop(cx)))
                .child(anchored().position(at).snap_to_window_with_margin(px(8.)).child(div().occlude().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(card))),
        )
        .with_priority(1)
        .into_any_element()
    }

    pub(super) fn name_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.naming = true;
        let words = self.place_name();
        self.name_field.update(cx, |s, cx| {
            let end = words.len();
            s.set_value(words, window, cx);
            s.focus(window, cx);
            s.set_selected_range(0..end, cx);
        });
        cx.notify();
    }

    /// To the cell, the block, the row or the named cells typed in the name
    /// box.
    pub(super) fn go_named(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.name_field.read(cx).value().trim().to_string();
        self.naming = false;
        window.focus(&self.focus_handle(cx), cx);
        let n = self.data.dims();
        let range = gridcraft_core::RangeRef::parse(&words);
        if let Ok(row) = words.replace([',', ' '], "").parse::<u32>() {
            let head = self.data.text().map_or(0, |d| d.head);
            let want = (row + head).saturating_sub(1);
            // A row is asked for by the number beside it.
            let to = match self.data.text().and_then(|d| d.shown.clone()) {
                Some(shown) => shown.partition_point(|r| *r < want) as u32,
                None => want,
            };
            let to = to.min(match &self.data { Data::Text(_) => n.0.saturating_sub(1), Data::Book(_) => gridcraft_core::MAX_ROWS - 1 });
            self.far((to, self.sel.active.1));
            self.choose(to, self.sel.active.1, cx);
        } else if let Some(r) = range {
            self.far((r.end.row.min(gridcraft_core::MAX_ROWS - 1), r.end.col.min(gridcraft_core::MAX_COLS - 1)));
            self.choose(r.start.row, r.start.col, cx);
            if !r.is_single() {
                self.sel.ranges = vec![Rg { r0: r.start.row, c0: r.start.col, r1: if r.is_full_cols() { ALL } else { r.end.row }, c1: if r.is_full_rows() { ALL } else { r.end.col } }];
                self.sel.head = (r.end.row, r.end.col);
                self.keep_inside();
            }
        } else if self.data.book().is_some() && !words.is_empty() {
            if self.run("edit.goTo", json!({ "reference": words }), cx).is_some() {
                self.take_selection();
            }
        } else if let Some(d) = self.data.text().filter(|d| d.head > 0) {
            // A column by its name.
            let names = d.table.row(0);
            let at = names.iter().position(|c| c.eq_ignore_ascii_case(&words)).or_else(|| names.iter().position(|c| c.to_lowercase().contains(&words.to_lowercase())));
            if let Some(c) = at.filter(|_| !words.is_empty()) {
                self.choose(self.sel.active.0, c as u32, cx);
            }
        }
        self.look_at(self.sel.active);
        cx.notify();
    }

    /// A workbook's grid made to reach a cell.
    fn far(&mut self, to: (u32, u32)) {
        let n = self.data.dims();
        if let Some(b) = self.data.book_mut() {
            b.grown.0 += (to.0 + 40).saturating_sub(n.0);
            b.grown.1 += (to.1 + 4).saturating_sub(n.1);
            b.turn += 1;
        }
    }

    /// What is chosen, as the name box has it.
    pub(super) fn place_name(&self) -> String {
        let g = if self.single() { Rg::of(self.sel.active, self.sel.active) } else { self.sel.last() };
        // All of a table is as far as it goes.
        let g = g.within(self.data.dims()).filter(|_| self.data.text().is_some() && g.rows() && g.cols()).unwrap_or(g);
        match &self.data {
            Data::Text(d) if g.one() => {
                let (r, c) = self.sel.active;
                let name = gridcraft_core::col_to_letters(c);
                if r < d.head { name } else { format!("{name}{}", d.row(r).saturating_add(1) - d.head as usize) }
            }
            Data::Book(_) if g.one() || self.sel.ranges.len() > 1 => gridcraft_core::CellRef::new(self.sel.active.0, self.sel.active.1).a1(),
            Data::Text(d) if !g.rows() && !g.cols() => {
                let name = |r: u32, c: u32| format!("{}{}", gridcraft_core::col_to_letters(c), (d.row(r).saturating_add(1)).saturating_sub(d.head as usize).max(1));
                format!("{}:{}", name(g.r0, g.c0), name(g.r1, g.c1))
            }
            _ => a1(g),
        }
    }
}
