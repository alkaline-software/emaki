//! Writing in the grid: the field that opens over a cell, the keys, the
//! clipboard, filling, and what is done to whole rows and columns.

use gridcraft_core::CellRef;
use file_core::table::ops::{self, Transform};
use file_core::table::query;
use serde_json::json;

use super::data::a1;
use super::*;

/// A pasted text as rows of cells: a tab between cells and a line a row,
/// as every spreadsheet copies them, with a cell in quotes where it holds
/// either. The line break after the last row is no row.
pub(super) fn pasted(text: &str) -> Vec<Vec<String>> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.strip_suffix('\n').unwrap_or(&text);
    let (mut rows, mut row, mut cell, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut chars = text.chars().peekable();
    // A quote opens a cell only where a spreadsheet would have put it: one
    // that is closed right before a tab or a line's end.
    let closes = |rest: &str| {
        let mut it = rest.char_indices().peekable();
        while let Some((_, c)) = it.next() {
            if c == '"' {
                match it.peek() {
                    Some((_, '"')) => {
                        it.next();
                    }
                    Some((_, '\t' | '\n')) | None => return true,
                    _ => return false,
                }
            }
        }
        false
    };
    let mut at = 0;
    while let Some(c) = chars.next() {
        at += c.len_utf8();
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                at += 1;
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            c if quoted => cell.push(c),
            '"' if cell.is_empty() && closes(&text[at..]) => quoted = true,
            '\t' => row.push(std::mem::take(&mut cell)),
            '\n' => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    row.push(cell);
    rows.push(row);
    rows
}

/// Cells as text for the clipboard, the other way.
pub(super) fn copied(rows: &[Vec<String>]) -> String {
    let cell = |c: &String| if c.contains(['\t', '\n', '"']) { format!("\"{}\"", c.replace('"', "\"\"")) } else { c.clone() };
    rows.iter().map(|r| r.iter().map(cell).collect::<Vec<_>>().join("\t")).collect::<Vec<_>>().join("\n")
}

/// Whether the keys pointed at go into the formula at `caret`: it is being
/// written, and what stands before the caret wants a cell.
fn wants_cell(text: &str, caret: usize) -> bool {
    text.starts_with('=') && text.get(..caret).and_then(|t| t.trim_end().chars().last()).is_some_and(|c| "=+-*/^&(,:<>;".contains(c))
}

impl SheetPane {
    /// What is in the field, to see or to keep.
    pub(super) fn written(&self, cx: &App) -> String {
        self.field.read(cx).value().to_string()
    }

    fn can_write(&self, cx: &mut Context<Self>) -> bool {
        if let Some(b) = self.data.book() {
            if b.sheet().is_protected() {
                self.say(t("This sheet is protected."), cx);
                return false;
            }
        }
        self.data.dims().1 > 0 || self.data.text().is_some()
    }

    /// The chosen cell opened with what it holds. Others chosen with it stay
    /// so, for ⌘↩ to write in them too.
    pub(super) fn open(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_write(cx) {
            return;
        }
        let at = self.sel.active;
        // The cell may have been scrolled away from.
        self.reveal(at);
        let held = self.data.holds(at.0, at.1);
        let letters = self.data.book().map(|b| b.letters_at(CellRef::new(at.0, at.1), &held));
        self.field.update(cx, |s, cx| {
            let end = held.len();
            s.set_value(held, window, cx);
            s.set_selected_range(end..end, cx);
            s.focus(window, cx);
        });
        self.edit = Some(Edit { at, on: self.data.key().2, place, over: false, pointed: None, composing: false, letters });
        if !self.sel.has(at.0, at.1) {
            self.sel = Sel::at(at.0, at.1);
        }
        cx.notify();
    }

    /// Opened by what was just typed, which is in the field already.
    pub(super) fn open_over(&mut self, cx: &mut Context<Self>) {
        if !self.can_write(cx) {
            let field = self.field.clone();
            cx.defer(move |cx| {
                if let Some(w) = cx.active_window() {
                    let _ = w.update(cx, |_, window, cx| field.update(cx, |s, cx| s.set_value("", window, cx)));
                }
            });
            return;
        }
        self.reveal(self.sel.active);
        let letters = self.data.book().is_some().then(|| super::runs::Letters::of(vec![], &self.written(cx)));
        self.edit = Some(Edit { at: self.sel.active, on: self.data.key().2, place: Place::Cell, over: true, pointed: None, composing: false, letters });
    }

    /// The field drawn anew: letters an input method is still at open the cell as typed ones do, and taken back leave it as it was.
    pub(super) fn composed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let marked = self.field.update(cx, |s, cx| EntityInputHandler::marked_text_range(s, window, cx)).is_some_and(|r| !r.is_empty());
        match self.edit.as_mut() {
            None if marked => {
                self.open_over(cx);
                if let Some(e) = self.edit.as_mut() {
                    e.composing = true;
                }
                cx.notify();
            }
            Some(e) if e.composing && !marked => {
                e.composing = false;
                if self.written(cx).is_empty() {
                    self.edit = None;
                }
                cx.notify();
            }
            _ => {}
        }
    }

    /// The field a cell is written in.
    pub fn written_in(&self) -> Entity<TextareaState> {
        self.field.clone()
    }

    /// Words as if they were typed.
    pub fn type_in(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.field.update(cx, |s, cx| {
            s.focus(window, cx);
            EntityInputHandler::replace_text_in_range(s, None, words, window, cx);
        });
    }

    /// The caret where the press that opened the cell was.
    pub(super) fn caret_to(&mut self, p: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.edit.as_ref() else { return };
        let words = self.written(cx);
        if let Some(caret) = self.letter_at(p, window, cx) {
            self.field.update(cx, |s, cx| s.set_selected_range(caret..caret, cx));
            return;
        }
        if words.contains('\n') || words.starts_with('=') || words.is_empty() {
            return;
        }
        let b = self.cell_box(&self.geo(), e.at.0, e.at.1);
        let hand = self.hand(e.at.0, e.at.1, &self.geo(), cx.theme(), window);
        let run = TextRun { len: words.len(), font: hand.font.clone(), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
        let x = p.x - self.frame.get().left() - b.left() - hand.stand(&words, b.size, self.geo().k as f32, window).left;
        let caret = window.text_system().shape_line(words.into(), hand.words, &[run], None).closest_index_for_x(x);
        self.field.update(cx, |s, cx| s.set_selected_range(caret..caret, cx));
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit = None;
        self.field.update(cx, |s, cx| s.set_value("", window, cx));
    }

    /// Left as it was.
    pub(super) fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.come_home(cx);
        if let Some(e) = self.edit.take().filter(|e| !self.sel.has(e.at.0, e.at.1)) {
            self.sel = Sel::at(e.at.0, e.at.1);
        }
        self.close(window, cx);
        cx.notify();
    }

    /// What was written goes into its cell, which is no longer being
    /// written in. What the workbook refuses (a formula that is none, a
    /// value a rule keeps out) stays as it was typed, to be mended.
    pub(super) fn enter(&mut self, cx: &mut Context<Self>) -> bool {
        self.come_home(cx);
        self.letters_follow(cx);
        let Some(e) = self.edit.clone() else { return true };
        let words = self.written(cx);
        if words != self.data.holds(e.at.0, e.at.1) || e.letters.as_ref().is_some_and(|l| l.changed) {
            if let Some((why, goes)) = self.data.book().and_then(|b| b.refused(CellRef::new(e.at.0, e.at.1), &words)) {
                self.say(why, cx);
                if !goes {
                    return false;
                }
            }
            if !self.put(vec![(e.at.0, e.at.1, words.clone())], cx) {
                return false;
            }
            self.letters_in(&[e.at], &words, e.letters, cx);
        }
        self.edit = None;
        self.sel = Sel::at(e.at.0, e.at.1);
        true
    }

    /// The same, and the choice moves on. False where the cell stays open.
    pub(super) fn commit(&mut self, step: Option<(i64, i64)>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(e) = self.edit.clone() else { return true };
        if !self.enter(cx) {
            return false;
        }
        self.close(window, cx);
        if let Some((rows, cols)) = step {
            if cols != 0 && self.tab_from.is_none() {
                self.tab_from = Some(e.at.1);
            }
            // Enter after Tab goes back to the column Tab began in.
            match self.tab_from.filter(|_| rows > 0) {
                Some(c) => {
                    self.tab_from = None;
                    self.select(e.at.0, c, cx);
                    self.step(rows, 0, false, false, cx);
                }
                None => self.step(rows, cols, false, false, cx),
            }
        }
        cx.notify();
        true
    }

    /// Return and Tab in a cell being written in: on to the next, among those chosen where there are several.
    fn commit_on(&mut self, by: i64, across: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.come_home(cx);
        let at = self.edit.as_ref().map(|e| e.at);
        let several = Some(self.sel.clone()).filter(|s| !self.single() && Some(s.active) == at);
        let Some(sel) = several else {
            self.commit(Some(if across { (0, by) } else { (by, 0) }), window, cx);
            return;
        };
        if self.commit(None, window, cx) {
            self.sel = sel;
            self.go_on(by, across, cx);
        }
    }

    /// The cell written in goes on among those chosen, which stay so. Whether there are several.
    fn go_on(&mut self, by: i64, across: bool, cx: &mut Context<Self>) -> bool {
        let Some(to) = self.next_in(by, across) else { return false };
        self.sel.active = to;
        self.reveal(to);
        self.side_again();
        cx.notify();
        true
    }

    /// The words being written in every chosen cell, a formula's cells
    /// counted from each.
    fn commit_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.come_home(cx);
        let Some(e) = self.edit.clone() else { return };
        let (words, chosen, letters) = (self.written(cx), self.sel.clone(), e.letters.clone());
        let blocks = self.blocks();
        self.mind();
        let mark = self.data.book().map(|b| b.mark());
        if self.data.book().is_none() {
            let cells = blocks.iter().flat_map(|b| (b.r0..=b.r1).flat_map(move |r| (b.c0..=b.c1).map(move |c| (r, c)))).chain([e.at]).map(|(r, c)| (r, c, words.clone())).collect();
            self.put(cells, cx);
        } else if !self.enter(cx) {
            // The first of them says whether it can be.
            return;
        }
        self.close(window, cx);
        self.sel = chosen;
        if let Some(mark) = mark {
            if !self.sel.last().one() || self.sel.ranges.len() > 1 {
                let range = blocks.iter().map(|g| a1(*g)).collect::<Vec<_>>().join(",");
                self.run("range.fill", json!({"range": range, "input": words}), cx);
                let cells: Vec<_> = blocks.iter().filter(|b| b.r1 != ALL && b.c1 != ALL).flat_map(|b| (b.r0..=b.r1).flat_map(move |r| (b.c0..=b.c1).map(move |c| (r, c)))).collect();
                self.letters_in(&cells, &words, letters, cx);
            }
            if let Some(b) = self.data.book_mut() {
                b.gather(mark);
            }
            self.after(cx);
        }
        cx.notify();
    }

    /// Values into cells, as one step, what stood in their way said.
    /// Whether all went in.
    pub(super) fn put(&mut self, cells: Vec<(u32, u32, String)>, cx: &mut Context<Self>) -> bool {
        if cells.is_empty() {
            return true;
        }
        self.mind();
        let put = self.data.put(cells);
        let all = put.is_ok();
        if let Err(why) = put {
            self.say(why, cx);
        }
        self.copied = None;
        self.keep_inside();
        self.after(cx);
        all
    }

    /// What is chosen, kept before a change for an undo to come back to. A workbook's engine keeps its own with each step, and is told of this one first.
    pub(super) fn mind(&mut self) {
        self.before = Some(self.sel.clone());
        let (active, ranges) = (self.sel.active, self.sel.ranges.iter().map(|g| a1(*g)).collect::<Vec<_>>().join(","));
        if let Some(b) = self.data.book_mut() {
            let _ = b.run("selection.set", json!({"range": ranges, "active": CellRef::new(active.0, active.1).a1()}));
        }
    }

    /// One of the workbook engine's commands, on what is chosen.
    pub(super) fn run(&mut self, id: &str, params: serde_json::Value, cx: &mut Context<Self>) -> Option<serde_json::Value> {
        if self.letters_dress(id, &params, cx) {
            return Some(serde_json::Value::Null);
        }
        self.mind();
        let b = self.data.book_mut()?;
        let out = b.run(id, params);
        let out = match out {
            Ok(v) => Some(v),
            Err(why) => {
                self.say(why, cx);
                None
            }
        };
        self.keep_inside();
        self.after(cx);
        out
    }

    /// A cell or a block pointed at goes into the formula being written.
    /// Whether it was wanted there.
    pub(super) fn point_at(&mut self, from: (u32, u32), to: (u32, u32), window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.data.book().is_none() {
            return false;
        }
        let Some(e) = self.edit.clone() else { return false };
        let text = self.written(cx);
        let sel = self.field.read(cx).selected_range();
        let span = match e.pointed.clone().filter(|p| p.0.end == sel.end && p.0.end <= text.len()) {
            Some(p) => p.0,
            None if wants_cell(&text, sel.start) => sel,
            None => return false,
        };
        // A cell of another sheet is named with it.
        let sheet = self.data.book().filter(|_| self.away()).map(|b| super::names::sheet(&b.sheet().name)).unwrap_or_default();
        let name = format!("{sheet}{}", a1(Rg::of(from, to)));
        let now = format!("{}{name}{}", &text[..span.start], &text[span.end..]);
        let end = span.start + name.len();
        self.field.update(cx, |s, cx| {
            s.set_value(now, window, cx);
            s.set_selected_range(end..end, cx);
            s.focus(window, cx);
        });
        if let Some(e) = self.edit.as_mut() {
            e.pointed = Some((span.start..end, from, to));
        }
        cx.notify();
        true
    }

    /// Whether a formula is being written and a cell would go into it now, or it is on another sheet for one already.
    pub(super) fn pointing(&self, cx: &App) -> bool {
        let Some(e) = self.edit.as_ref().filter(|_| self.data.book().is_some()) else { return false };
        let (text, caret) = (self.written(cx), self.field.read(cx).selected_range().end);
        self.away() || wants_cell(&text, caret) || e.pointed.as_ref().is_some_and(|p| p.0.end == caret)
    }

    // -- the keys

    /// A key, before anything else hears it. Whether it was the grid's.
    pub(super) fn key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.covered {
            return false;
        }
        if self.menus.open.is_some() {
            if k.key == "escape" {
                self.menus.close(cx);
                cx.notify();
                return true;
            }
            return false;
        }
        // A card of options has its own keys.
        if self.form.is_some() {
            return false;
        }
        if k.key == "escape" && (self.pop.is_some() || self.ask.is_some()) {
            self.close_pop(cx);
            window.focus(&self.focus_handle(cx), cx);
            return true;
        }
        if self.leaf.writing.is_some() {
            return self.end_key(k, window, cx);
        }
        if self.titled.is_some() {
            return false;
        }
        if self.inside.is_some() {
            // They are the shape's words.
            if k.key == "escape" {
                self.words_done(true, window, cx);
                return true;
            }
            return false;
        }
        if self.find_key(k, window, cx) {
            return true;
        }
        if !self.focus_handle(cx).is_focused(window) {
            if k.key == "escape" && self.naming {
                window.focus(&self.focus_handle(cx), cx);
                return true;
            }
            return false;
        }
        // Ink the lasso holds, and a pen put down.
        if self.pages.on == super::tools::Tab::Draw && self.edit.is_none() {
            let e = KeyDownEvent { keystroke: k.clone(), is_held: false, prefer_character_input: false };
            if crate::ink::key(self, &e, window, cx) {
                return true;
            }
        }
        if k.key == "escape" && self.draw_off(cx) {
            return true;
        }
        if self.edit.is_none() && self.object_key(k, window, cx) {
            return true;
        }
        if self.edit.is_some() { self.key_writing(k, window, cx) } else { self.key_choosing(k, window, cx) }
    }

    /// ⇧⌘V asked for in the menu: what was copied as its values. A cell being
    /// written in is a field.
    pub(crate) fn paste_plain_key(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let here = self.edit.is_none() && self.focus_handle(cx).is_focused(window);
        if here {
            self.paste(true, cx);
        }
        here
    }

    fn key_writing(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.key_gray(k, window, cx) {
            cx.notify();
            return true;
        }
        let m = k.modifiers;
        let over = self.edit.as_ref().is_some_and(|e| e.over);
        match k.key.as_str() {
            "enter" if m.alt => {
                self.field.update(cx, |s, cx| s.insert("\n", window, cx));
            }
            // The same into every chosen cell.
            "enter" if m.secondary(cx) => self.commit_all(window, cx),
            "enter" => self.commit_on(if m.shift { -1 } else { 1 }, false, window, cx),
            "tab" if !m.secondary(cx) && !m.control => self.commit_on(if m.shift { -1 } else { 1 }, true, window, cx),
            "escape" => self.cancel(window, cx),
            "pageup" | "pagedown" if (m.control || m.secondary(cx)) && self.pointing(cx) => return self.turn_sheet(if k.key == "pageup" { -1 } else { 1 }, window, cx),
            "b" | "i" | "u" if m.secondary(cx) && !m.shift && !m.alt && !m.control && self.letters().is_some() => self.menu_act(match k.key.as_str() { "b" => "bold", "i" => "italic", _ => "underline" }, window, cx),
            "x" if m.secondary(cx) && m.shift && self.letters().is_some() => self.menu_act("strike", window, cx),
            "z" if m.secondary(cx) && !m.alt => return self.letters_back(m.shift, cx),
            // Typing over a cell and writing in it, by turns: which of them an arrow is for.
            "f2" => {
                if let Some(e) = self.edit.as_mut() {
                    (e.over, e.pointed) = (!e.over, None);
                }
            }
            // The cell named at the caret held in place, a way more at each press.
            "f4" | "t" if self.data.book().is_some() && (k.key == "f4" || m.secondary(cx) && !m.shift && !m.alt) => {
                let (text, caret) = (self.written(cx), self.field.read(cx).selected_range().end);
                if let Some((now, span)) = super::names::held(&text, caret) {
                    self.field.update(cx, |s, cx| {
                        s.set_value(now, window, cx);
                        s.set_selected_range(span.end..span.end, cx);
                    });
                    // The cells last pointed at, where they are these.
                    if let Some(e) = self.edit.as_mut() {
                        e.pointed = e.pointed.take().filter(|p| p.0.start == span.start).map(|p| (span, p.1, p.2));
                    }
                }
            }
            "up" | "down" | "left" | "right" if over && !m.alt => {
                // With a formula that wants a cell, an arrow points at one, and with ⇧ takes the block further.
                let (dr, dc) = arrow(&k.key);
                let far = m.secondary(cx) || m.control;
                let text = self.written(cx);
                let caret = self.field.read(cx).selected_range().end;
                let was = self.edit.as_ref().and_then(|e| e.pointed.clone()).filter(|p| p.0.end == caret && p.1.0 != ALL && p.2.0 != ALL && p.2.1 != ALL);
                if self.data.book().is_some() && (was.is_some() || wants_cell(&text, caret)) {
                    let at = self.edit.as_ref().map(|e| e.at).filter(|_| !self.away()).unwrap_or(self.sel.active);
                    let (first, last) = was.map_or((at, at), |p| (p.1, p.2));
                    let from = if m.shift { last } else { first };
                    let to = if far {
                        self.edge(from, dr, dc)
                    } else {
                        let geo = self.geo();
                        (self.step_line(&geo, from.0, dr, false), self.step_line(&geo, from.1, dc, true))
                    };
                    if self.point_at(if m.shift { first } else { to }, to, window, cx) {
                        self.reveal(to);
                        return true;
                    }
                }
                if m.shift || far {
                    // The words' own.
                    return false;
                }
                self.commit(Some((dr, dc)), window, cx);
            }
            _ => {
                if let Some(e) = self.edit.as_mut() {
                    e.pointed = None;
                }
                return false;
            }
        }
        true
    }

    fn key_choosing(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = k.modifiers;
        let (cmd, book) = (m.secondary(cx), self.data.book().is_some());
        let ctrl = m.control && cfg!(any(target_os = "macos", target_os = "ios"));
        let key = k.key.as_str();
        match key {
            "up" | "down" | "left" | "right" => {
                let (dr, dc) = arrow(key);
                match (m.alt, m.shift, cmd || ctrl) {
                    (true, false, false) => self.menu_act(match key { "up" => "row-above", "down" => "row-below", "left" => "col-left", _ => "col-right" }, window, cx),
                    (true, true, false) => self.nudge(dr, dc, cx),
                    (_, shift, far) => {
                        self.tab_from = None;
                        self.step(dr, dc, shift, far, cx);
                    }
                }
            }
            "tab" if !cmd && !ctrl && self.go_on(if m.shift { -1 } else { 1 }, true, cx) => {}
            "tab" if !cmd && !ctrl => {
                if self.tab_from.is_none() {
                    self.tab_from = Some(self.sel.active.1);
                }
                let by = if m.shift { -1 } else { 1 };
                // At a row's end it goes on in the next.
                let (n, at) = (self.data.dims(), self.sel.active);
                if self.data.text().is_some() && !m.shift && at.1 + 1 >= n.1 && at.0 + 1 < n.0 {
                    self.select(at.0 + 1, 0, cx);
                } else if self.data.text().is_some() && m.shift && at.1 == 0 && at.0 > 0 {
                    self.select(at.0 - 1, n.1 - 1, cx);
                } else {
                    self.step(0, by, false, false, cx);
                }
            }
            "enter" if !cmd && !ctrl && !m.alt && self.go_on(if m.shift { -1 } else { 1 }, false, cx) => {}
            "enter" if !cmd && !ctrl && !m.alt => {
                // After Tab it goes back to the column that began in, as from a cell being written in.
                if let Some(c) = self.tab_from.take().filter(|_| !m.shift) {
                    self.choose(self.sel.active.0, c, cx);
                }
                self.step(if m.shift { -1 } else { 1 }, 0, false, false, cx);
            }
            "f2" => self.open(Place::Cell, window, cx),
            // To the cells a formula reads, and to those that read the cell.
            "[" | "]" if cmd && book && !m.alt => {
                self.told(if key == "[" { "formulas.tracePrecedents" } else { "formulas.traceDependents" }, cx);
            }
            // The first cell that scrolls, with the sheet at its beginning.
            "home" if cmd || ctrl => {
                let (n, held) = (self.geo().n, self.geo().held);
                self.go((held.0.min(n.0.saturating_sub(1)), held.1.min(n.1.saturating_sub(1))), m.shift, cx);
                self.scroll_to(f64::MIN, f64::MIN);
                self.reveal(self.sel.active);
            }
            "home" => {
                let held = self.geo().held.1;
                self.go((self.sel.head.0, if self.sel.head.1 > held { held } else { 0 }), m.shift, cx);
            }
            "end" if cmd || ctrl => {
                let n = self.data.filled();
                self.go((n.0.saturating_sub(1), n.1.saturating_sub(1)), m.shift, cx);
            }
            "end" => self.go((self.sel.head.0, self.data.filled().1.saturating_sub(1)), m.shift, cx),
            "pageup" | "pagedown" if ctrl || cmd => return self.turn_sheet(if key == "pageup" { -1 } else { 1 }, window, cx),
            "pageup" | "pagedown" => {
                let geo = self.geo();
                let (from, to) = self.span(&geo, false);
                let page = (to - from).max(40.);
                let by = if key == "pageup" { -page } else { page };
                let at = self.at.get();
                let from = if m.shift { self.sel.head } else { self.sel.active };
                let to = geo.row_at((geo.y(from.0) + by).max(0.));
                self.scroll_to(at.0, at.1 + by);
                self.grow();
                self.go((to, from.1), m.shift, cx);
            }
            "backspace" | "delete" if cmd => {
                let cols = self.sel.ranges.iter().all(|g| g.cols() && !g.rows());
                self.menu_act(if cols { "cols-out" } else { "rows-out" }, window, cx);
            }
            "backspace" | "delete" if !m.alt && !ctrl => self.menu_act("clear", window, cx),
            "space" if m.shift && !cmd => {
                let rows = self.lines(false);
                self.sel.ranges = runs(&rows).into_iter().map(|(a, b)| Rg { r0: a, r1: b, c0: 0, c1: ALL }).collect();
                cx.notify();
            }
            "space" if m.control => {
                let cols = self.lines(true);
                self.sel.ranges = runs(&cols).into_iter().map(|(a, b)| Rg { r0: 0, r1: ALL, c0: a, c1: b }).collect();
                cx.notify();
            }
            "space" if !m.modified() && self.data.book().is_some_and(|b| b.box_at(CellRef::new(self.sel.active.0, self.sel.active.1)).is_some()) => {
                self.run("cell.toggleCheckbox", json!({}), cx);
            }
            "escape" => {
                if let Some(b) = self.data.book_mut().filter(|b| b.session.format_painter.is_some()) {
                    b.session.format_painter = None;
                    cx.notify();
                    return true;
                }
                if self.copied.take().is_some() {
                    // What was to be cut stays, and is pasted as words from here on.
                    if self.cut_runs.take().is_some() || self.data.book().is_some_and(|b| b.session.clipboard.as_ref().is_some_and(|c| c.cut)) {
                        self.copied_text.clear();
                        if let Some(b) = self.data.book_mut() {
                            b.session.clipboard = None;
                        }
                    }
                } else {
                    let at = self.sel.active;
                    if self.sel == Sel::at(at.0, at.1) {
                        return false;
                    }
                    self.sel = Sel::at(at.0, at.1);
                }
                cx.notify();
            }
            "a" if cmd && !m.shift => self.select_more(cx),
            "c" if cmd && m.alt => self.copy(true, false, cx),
            "c" if cmd && !m.shift => self.copy(false, false, cx),
            "x" if cmd && !m.shift => self.copy(false, true, cx),
            "x" if cmd && book => self.menu_act("strike", window, cx),
            "v" if cmd => self.paste(m.shift || m.alt, cx),
            "z" if cmd => self.turn_back(m.shift, cx),
            "y" if cmd && !cfg!(any(target_os = "macos", target_os = "ios")) => self.turn_back(true, cx),
            "d" if cmd && m.shift => self.menu_act("rows-twice", window, cx),
            "d" if cmd => self.menu_act("fill-down", window, cx),
            "r" if cmd && !m.shift => self.menu_act("fill-right", window, cx),
            "b" if cmd && book => self.menu_act("bold", window, cx),
            "i" if cmd && book => self.menu_act("italic", window, cx),
            "u" if cmd && book => self.menu_act("underline", window, cx),
            "e" if cmd && !m.shift => self.find_chosen(window, cx),
            "g" if ctrl && !cmd => self.name_open(window, cx),
            "`" if ctrl && book => self.menu_act("show-formulas", window, cx),
            "=" if m.alt && book => self.menu_act("sum", window, cx),
            // Excel's own for the rest of the tools.
            "k" if cmd && !m.shift && !m.alt && book => self.card_here("link", window, cx),
            "k" | "j" if cmd && m.shift && book => {
                let by = if self.sel.last().cols() && !self.sel.last().rows() { "cols" } else { "rows" };
                self.run(if key == "k" { "data.group" } else { "data.ungroup" }, json!({ "by": by }), cx);
            }
            "t" if ctrl && !cmd && book => {
                self.run("insert.table", json!({}), cx);
            }
            "l" if m.control && m.shift && book => self.filter_tool(window, cx),
            "f9" if book => {
                self.run(if m.shift { "formulas.calculateSheet" } else { "formulas.calculateNow" }, json!({}), cx);
            }
            "f3" if (m.control || cmd) && book => self.card_here(if m.shift { "names-from" } else { "names" }, window, cx),
            "1" | "!" if m.control && m.shift && book => self.menu_act("as-number", window, cx),
            "3" | "#" if m.control && m.shift && book => self.menu_act("as-date", window, cx),
            "4" | "$" if m.control && m.shift && book => self.menu_act("as-currency", window, cx),
            "5" | "%" if m.control && m.shift && book => self.menu_act("as-percent", window, cx),
            ";" if m.control => {
                let now = chrono::Local::now().format(if m.shift { "%H:%M" } else { "%Y-%m-%d" }).to_string();
                let at = self.sel.active;
                self.put(vec![(at.0, at.1, now)], cx);
            }
            _ => return false,
        }
        true
    }

    /// A move to a cell, or the block taken to it.
    fn go(&mut self, to: (u32, u32), extend: bool, cx: &mut Context<Self>) {
        if extend {
            self.extend(to.0, to.1, cx);
            self.reveal(to);
        } else {
            self.select(to.0, to.1, cx);
        }
    }

    pub(super) fn turn_sheet(&mut self, by: i64, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(b) = self.data.book() else { return false };
        let shown: Vec<usize> = b.wb().sheets.iter().enumerate().filter(|(_, s)| s.visibility == gridcraft_model::Visibility::Visible).map(|(i, _)| i).collect();
        let at = shown.iter().position(|i| *i == b.ix()).unwrap_or(0) as i64;
        if let Some(to) = usize::try_from(at + by).ok().and_then(|i| shown.get(i)).copied() {
            self.show_sheet(to, window, cx);
        }
        true
    }

    /// Back a step, or forward again, with what was chosen for it. The view goes there where none of it is in sight.
    pub(super) fn turn_back(&mut self, forward: bool, cx: &mut Context<Self>) {
        let was = self.data.book().map(|b| b.ix());
        let (names, rev) = (self.sheet_names(), self.data.text().map(|d| d.table.rev()));
        let left = (self.sel.clone(), self.at.get());
        let Some(at) = self.data.undo(forward) else { return };
        self.copied = None;
        if let Some(was) = was {
            self.places.insert(was, left);
            self.named_again(&names);
            let now = self.data.book().map(|b| b.ix()).unwrap_or(0);
            if names.get(was) != self.sheet_names().get(now) {
                self.on_sheet(now, cx);
            }
            self.take_selection();
        } else {
            let now = self.data.text().map(|d| d.table.rev());
            let step = if forward { now } else { rev };
            let plain = self.data.text().is_some_and(|d| d.shown.is_none());
            let kept = step.and_then(|s| self.steps.get(&s)).filter(|s| plain || s.has(at.0, at.1)).cloned();
            self.sel = kept.unwrap_or_else(|| Sel::at(at.0, at.1));
            self.rev = now.unwrap_or(0);
            self.keep_inside();
        }
        if !self.chosen_seen() {
            self.look_at(self.sel.active);
        }
        self.side_again();
        self.after(cx);
    }

    pub(super) fn sheet_names(&self) -> Vec<String> {
        self.data.book().map(|b| b.wb().sheets.iter().map(|s| s.name.clone()).collect()).unwrap_or_default()
    }

    /// Where each sheet was left, after sheets came, went or changed places: `was` is what they were called in order before it.
    pub(super) fn named_again(&mut self, was: &[String]) {
        let now = self.sheet_names();
        if now != was {
            let find = |ix: usize| was.get(ix).and_then(|name| now.iter().position(|n| n == name));
            self.places = std::mem::take(&mut self.places).into_iter().filter_map(|(ix, place)| Some((find(ix)?, place))).collect();
        }
    }

    // -- the clipboard

    /// The chosen cells as rows. Blocks apart from each other that share
    /// their rows or their columns are put together.
    pub(super) fn chosen(&self, head: bool) -> Vec<Vec<String>> {
        let n = self.data.filled();
        let blocks = self.blocks();
        let Some(first) = blocks.first() else { return Vec::new() };
        let same_rows = blocks.iter().all(|b| (b.r0, b.r1) == (first.r0, first.r1));
        let (rows, cols): (Vec<u32>, Vec<u32>) = if blocks.len() == 1 || same_rows {
            let mut cols: Vec<u32> = blocks.iter().flat_map(|b| b.c0..=b.c1).collect();
            cols.sort_unstable();
            cols.dedup();
            ((first.r0..=first.r1).collect(), cols)
        } else {
            let mut rows: Vec<u32> = blocks.iter().flat_map(|b| b.r0..=b.r1).collect();
            rows.sort_unstable();
            rows.dedup();
            (rows, (first.c0..=first.c1).collect())
        };
        let hidden = |r: u32| self.data.book().is_some_and(|b| b.sheet().is_row_filtered(r));
        let mut rows: Vec<u32> = rows.into_iter().filter(|r| *r < n.0.max(first.r1 + 1) && !hidden(*r)).collect();
        if let Some(d) = self.data.text().filter(|d| head && d.head > 0) {
            rows.retain(|r| *r >= d.head);
            rows.splice(0..0, 0..d.head);
        }
        rows.into_iter().map(|r| cols.iter().map(|c| self.data.says(r, *c)).collect()).collect()
    }

    pub(super) fn copy(&mut self, head: bool, cut: bool, cx: &mut Context<Self>) {
        const MOST: u64 = 20_000_000;
        let blocks = self.blocks();
        let cells: u64 = blocks.iter().map(|b| (b.r1 - b.r0 + 1) as u64 * (b.c1 - b.c0 + 1) as u64).sum();
        if cells > MOST {
            self.say(t("This is too much to copy at once."), cx);
            return;
        }
        let text = copied(&self.chosen(head));
        if self.data.book().is_some() {
            // Rows a filter keeps out are not copied, as Excel has it.
            let parted = blocks.iter().any(|b| (b.r0..=b.r1).any(|r| self.kept_out(r)));
            self.cut_runs = (cut && parted).then(|| (self.data.key().2, self.parts(&blocks)));
            let with = if parted { json!({ "range": self.parts(&blocks).iter().map(|g| a1(*g)).collect::<Vec<_>>().join(",") }) } else { json!({}) };
            let _ = self.run(if cut && !parted { "edit.cut" } else { "edit.copy" }, with, cx);
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        self.copied_text = text;
        self.copied = blocks.last().copied().map(|b| (b, self.data.key().2));
        if cut && self.data.text().is_some() {
            let keep = self.copied;
            self.clear(cx);
            self.copied = keep;
        }
        cx.notify();
    }

    /// What the system holds goes in from the first chosen cell. One value
    /// goes into every chosen cell, and a block is repeated where the
    /// choice is a whole number of times as large. What was copied here
    /// from a workbook keeps its formulas and its looks, but for `plain`.
    pub(super) fn paste(&mut self, plain: bool, cx: &mut Context<Self>) {
        if self.data.book().is_some() && self.put_copied(cx) {
            return;
        }
        let Some(item) = cx.read_from_clipboard() else { return };
        let Some(text) = item.text().filter(|t| !t.is_empty()) else {
            let picture = item.entries().iter().find_map(|e| if let ClipboardEntry::Image(i) = e { Some(i.bytes.clone()) } else { None });
            if let Some(bytes) = picture.filter(|_| self.data.book().is_some() && self.can_write(cx)) {
                self.put_picture(&bytes, cx);
            }
            return;
        };
        if !self.can_write(cx) {
            return;
        }
        let ours = text == self.copied_text;
        if let Some((from, runs)) = self.cut_runs.clone().filter(|_| ours && !plain) {
            return self.move_runs(from, runs, cx);
        }
        if self.data.book().is_some() && ours {
            let out = if plain { self.run("edit.pasteSpecial", json!({"what": "values"}), cx) } else { self.run("edit.paste", json!({}), cx) };
            if out.is_some() {
                self.take_selection();
                // What was cut has moved, once.
                if self.data.book().is_some_and(|b| b.session.clipboard.as_ref().is_none_or(|c| c.cut)) {
                    self.copied = None;
                    self.copied_text.clear();
                }
                self.after(cx);
            }
            return;
        }
        let rows = pasted(&text);
        let g = self.sel.last().within(self.data.dims()).unwrap_or(Rg::of(self.sel.active, self.sel.active));
        let (h, w) = (rows.len() as u32, rows.iter().map(Vec::len).max().unwrap_or(1) as u32);
        let (tall, wide) = (g.r1 - g.r0 + 1, g.c1 - g.c0 + 1);
        let (down, across) = (if tall % h == 0 { tall / h } else { 1 }, if wide % w == 0 { wide / w } else { 1 });
        if self.data.book().is_some() && down * across == 1 {
            // The engine's own reading of it, as one step of undo.
            let at = CellRef::new(g.r0, g.c0).a1();
            if self.run("edit.paste", json!({"at": at, "text": copied(&rows)}), cx).is_some() {
                self.sel.ranges = vec![Rg { r0: g.r0, c0: g.c0, r1: g.r0 + h - 1, c1: g.c0 + w - 1 }];
            }
            return;
        }
        let mut cells = Vec::with_capacity((h * w * down * across) as usize);
        for i in 0..down * h {
            for j in 0..across * w {
                let v = rows[(i % h) as usize].get((j % w) as usize).cloned().unwrap_or_default();
                cells.push((g.r0 + i, g.c0 + j, v));
            }
        }
        self.put(cells, cx);
        let at = self.sel.active;
        self.sel = Sel::at(at.0, at.1);
        self.sel.active = (g.r0, g.c0);
        self.sel.anchor = (g.r0, g.c0);
        self.sel.head = (g.r0 + down * h - 1, g.c0 + across * w - 1);
        self.sel.ranges = vec![Rg::of(self.sel.anchor, self.sel.head)];
        self.keep_inside();
        cx.notify();
    }

    /// Runs of rows cut from among others that a filter keeps out, put one under the other from the chosen cell on, with the formulas that read them following. As one step.
    fn move_runs(&mut self, from: usize, runs: Vec<Rg>, cx: &mut Context<Self>) {
        let (ix, at) = (self.data.key().2, self.sel.last());
        let (Some(first), Some(last)) = (runs.first().copied(), runs.last().copied()) else { return };
        let tall: u32 = runs.iter().map(|g| g.r1 - g.r0 + 1).sum();
        let to = Rg { r0: at.r0, c0: at.c0, r1: at.r0 + tall - 1, c1: at.c0 + (first.c1 - first.c0) };
        // Over the rows they come from, one would be written over before it is taken.
        if from == ix && to.r0 <= last.r1 && first.r0 <= to.r1 && to.c0 <= first.c1 && first.c0 <= to.c1 {
            return self.say(t("Rows cut with others hidden between them cannot be put over themselves."), cx);
        }
        self.mind();
        let Some(b) = self.data.book_mut() else { return };
        let name = b.wb().sheet(from).map(|s| super::names::sheet(&s.name)).unwrap_or_default();
        let mark = b.mark();
        let mut row = to.r0;
        let mut went = Ok(());
        for g in runs {
            let part = b.run("edit.cut", json!({"range": format!("{name}{}", a1(g)), "sheet": from})).and_then(|_| b.run("edit.paste", json!({"at": CellRef::new(row, to.c0).a1()})));
            if let Err(why) = part {
                went = Err(why);
                break;
            }
            row += g.r1 - g.r0 + 1;
        }
        b.session.clipboard = None;
        b.gather(mark);
        (self.cut_runs, self.copied) = (None, None);
        self.copied_text.clear();
        match went {
            Ok(()) => self.sel = Sel { active: (to.r0, to.c0), anchor: (to.r0, to.c0), head: (to.r1, to.c1), ranges: vec![to] },
            Err(why) => self.say(why, cx),
        }
        self.keep_inside();
        self.after(cx);
    }

    /// The chosen block carried by its frame to `to`, or with `copying` another of it put there. Formulas follow what is moved.
    pub(super) fn carry_cells(&mut self, to: Rg, copying: bool, cx: &mut Context<Self>) {
        let Some(g) = self.sel.last().within(self.data.dims()).filter(|g| *g != to) else { return };
        if (g.r0..=g.r1).any(|r| self.kept_out(r)) || (to.r0..=to.r1).any(|r| self.kept_out(r)) {
            return self.say(t("Cells cannot be carried over rows a filter keeps out."), cx);
        }
        if self.data.book().is_some() {
            self.mind();
            let Some(b) = self.data.book_mut() else { return };
            let mark = b.mark();
            // What was copied before stays what is pasted after.
            let held = b.session.clipboard.take();
            let at = CellRef::new(to.r0, to.c0).a1();
            let went = b.run(if copying { "edit.copy" } else { "edit.cut" }, json!({"range": a1(g)})).and_then(|_| b.run("edit.paste", json!({"at": at})));
            b.session.clipboard = held;
            b.gather(mark);
            if let Err(why) = went {
                self.say(why, cx);
                return self.after(cx);
            }
        } else {
            let mut cells: Vec<(u32, u32, String)> = Vec::new();
            for r in g.r0..=g.r1 {
                for c in g.c0..=g.c1 {
                    if !copying && !to.has(r, c) {
                        cells.push((r, c, String::new()));
                    }
                    cells.push((to.r0 + r - g.r0, to.c0 + c - g.c0, self.data.says(r, c)));
                }
            }
            self.put(cells, cx);
        }
        self.copied = None;
        let active = (self.sel.active.0 - g.r0 + to.r0, self.sel.active.1 - g.c0 + to.c0);
        self.sel = Sel { active, anchor: (to.r0, to.c0), head: (to.r1, to.c1), ranges: vec![to] };
        self.keep_inside();
        self.after(cx);
    }

    /// Blocks without the rows a filter keeps out.
    fn parts(&self, blocks: &[Rg]) -> Vec<Rg> {
        blocks
            .iter()
            .flat_map(|g| {
                let rows: Vec<u32> = (g.r0..=g.r1).filter(|r| !self.kept_out(*r)).collect();
                runs(&rows).into_iter().map(|(a, z)| Rg { r0: a, r1: z, ..*g })
            })
            .collect()
    }

    /// The engine's own selection taken up here, after a command that
    /// moves it.
    pub(super) fn take_selection(&mut self) {
        let Some(b) = self.data.book() else { return };
        let s = &b.doc().selection;
        let whole = |r: &gridcraft_core::RangeRef| Rg { r0: r.start.row, c0: r.start.col, r1: if r.is_full_cols() { ALL } else { r.end.row }, c1: if r.is_full_rows() { ALL } else { r.end.col } };
        self.sel = Sel { active: (s.active.row, s.active.col), anchor: (s.anchor.row, s.anchor.col), head: (s.current().end.row, s.current().end.col), ranges: s.ranges.iter().map(whole).collect() };
        self.keep_inside();
    }

    pub(super) fn clear(&mut self, cx: &mut Context<Self>) {
        if self.data.book().is_some() {
            self.run("edit.clearContents", json!({}), cx);
            return;
        }
        let cells: Vec<(u32, u32, String)> = self.blocks().iter().flat_map(|b| (b.r0..=b.r1).flat_map(move |r| (b.c0..=b.c1).map(move |c| (r, c, String::new())))).collect();
        self.put(cells, cx);
    }

    /// Each chosen cell made into something else.
    pub(super) fn transform(&mut self, how: Transform, cx: &mut Context<Self>) {
        let mut cells = Vec::new();
        for b in self.blocks() {
            for r in (b.r0..=b.r1).filter(|r| !self.kept_out(*r)) {
                for c in b.c0..=b.c1 {
                    let was = self.data.holds(r, c);
                    if was.is_empty() || (was.starts_with('=') && self.data.book().is_some()) {
                        continue;
                    }
                    let now = how.of(&was);
                    if now != was {
                        cells.push((r, c, now));
                    }
                }
            }
        }
        self.put(cells, cx);
    }

    // -- filling

    /// The chosen block gone on with into `to`, which it is part of.
    pub(super) fn fill(&mut self, to: Rg, _: &mut Window, cx: &mut Context<Self>) {
        let g = self.sel.last();
        if self.data.book().is_some() {
            // With rows kept out by a filter there is no series to go on with: the cells are repeated.
            let mode = if (to.r0..=to.r1).any(|r| self.kept_out(r)) { "copy" } else { "series" };
            if self.run("edit.autoFill", json!({"source": a1(g), "target": a1(to), "mode": mode}), cx).is_some() {
                self.sel.ranges = vec![to];
            }
            self.keep_inside();
            return;
        }
        let Some(g) = g.within(self.data.dims()) else { return };
        let mut cells = Vec::new();
        let down = (to.c0, to.c1) == (g.c0, g.c1);
        let lines = if down { g.c0..=g.c1 } else { g.r0..=g.r1 };
        for line in lines {
            let seed: Vec<String> = if down { (g.r0..=g.r1).map(|r| self.data.says(r, line)).collect() } else { (g.c0..=g.c1).map(|c| self.data.says(line, c)).collect() };
            let seed: Vec<std::borrow::Cow<str>> = seed.iter().map(|s| s.as_str().into()).collect();
            let (a, b, x, y) = if down { (g.r0, g.r1, to.r0, to.r1) } else { (g.c0, g.c1, to.c0, to.c1) };
            let mut place = |at: u32, v: String| cells.push(if down { (at, line, v) } else { (line, at, v) });
            for (i, v) in ops::series(&seed, (y - b) as usize, false).into_iter().enumerate() {
                place(b + 1 + i as u32, v);
            }
            for (i, v) in ops::series(&seed, (a - x) as usize, true).into_iter().enumerate() {
                place(a - 1 - i as u32, v);
            }
        }
        self.put(cells, cx);
        self.sel.ranges = vec![to];
        self.keep_inside();
    }

    /// Down as far as the column beside it goes.
    pub(super) fn fill_to_neighbors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(g) = self.sel.last().within(self.data.dims()) else { return };
        let n = self.data.filled();
        let beside = [g.c0.checked_sub(1), Some(g.c1 + 1).filter(|c| *c < n.1)].into_iter().flatten().find(|c| self.data.is_filled(g.r1, *c) && self.data.is_filled(g.r1 + 1, *c));
        let Some(c) = beside else { return };
        let mut end = g.r1;
        while end + 1 < n.0 && self.data.is_filled(end + 1, c) {
            end += 1;
        }
        if end > g.r1 {
            self.fill(Rg { r1: end, ..g }, window, cx);
        }
    }

    /// The first row of what is chosen into the rest of it, or the first
    /// column. One cell alone takes what is over it, or before it.
    pub(super) fn fill_in(&mut self, down: bool, cx: &mut Context<Self>) {
        if self.data.book().is_some() {
            self.run(if down { "edit.fillDown" } else { "edit.fillRight" }, json!({}), cx);
            return;
        }
        let mut cells = Vec::new();
        for b in self.blocks() {
            let alone = if down { b.r0 == b.r1 } else { b.c0 == b.c1 };
            if alone && (if down { b.r0 } else { b.c0 }) == 0 {
                continue;
            }
            for r in b.r0..=b.r1 {
                for c in b.c0..=b.c1 {
                    let from = match (down, alone) {
                        (true, true) => (r - 1, c),
                        (true, false) => (b.r0, c),
                        (false, true) => (r, c - 1),
                        (false, false) => (r, b.c0),
                    };
                    if from != (r, c) {
                        cells.push((r, c, self.data.says(from.0, from.1)));
                    }
                }
            }
        }
        self.put(cells, cx);
    }

    // -- rows and columns

    /// As many rows or columns as are chosen, put in before them or after.
    pub(super) fn insert(&mut self, col: bool, after: bool, cx: &mut Context<Self>) {
        let lines = self.lines(col);
        let (Some(first), Some(last)) = (lines.first().copied(), lines.last().copied()) else {
            // A table with nothing in it begins with a cell.
            if let Some(d) = self.data.text_mut() {
                d.table.insert_rows(0, &[vec![""]]);
                d.measure(None);
                d.look_again();
                self.after(cx);
            }
            return;
        };
        let count = lines.len().min(1000) as u32;
        self.mind();
        // Over the columns' names there is no row to put in.
        let head = self.data.text().map_or(0, |d| if col { 0 } else { d.head });
        let at = if after { last + 1 } else { first }.max(head);
        match &mut self.data {
            Data::Text(d) => {
                if col {
                    d.shift(|c| Some(if c >= at { c + count } else { c }), d.head, |t| t.insert_cols(at as usize, count as usize, |_| Vec::new()));
                } else {
                    let row = if at < d.rows() { d.row(at) } else { d.table.rows() };
                    d.table.insert_rows(row, &vec![Vec::<String>::new(); count as usize]);
                    // A row put in shows whatever the filter says of it.
                    if let Some(shown) = d.shown.as_mut() {
                        let shown = Arc::make_mut(shown);
                        shown.iter_mut().filter(|r| **r >= row as u32).for_each(|r| *r += count);
                        shown.splice(at as usize..at as usize, row as u32..row as u32 + count);
                    }
                }
                d.look_again();
            }
            Data::Book(b) => {
                let name = gridcraft_core::col_to_letters;
                let out = if col { b.run("home.insertColumns", json!({"cols": format!("{}:{}", name(at), name(at + count - 1))})) } else { b.run("home.insertRows", json!({"rows": format!("{}:{}", at + 1, at + count)})) };
                if let Err(why) = out {
                    self.say(why, cx);
                }
            }
        }
        self.copied = None;
        let (r, c) = self.sel.active;
        self.select(if col { r } else { at }, if col { at } else { c }, cx);
        self.after(cx);
    }

    /// The chosen rows or columns taken out.
    pub(super) fn take_out(&mut self, col: bool, cx: &mut Context<Self>) {
        let lines = self.lines(col);
        if lines.is_empty() {
            return;
        }
        self.mind();
        match &mut self.data {
            Data::Text(d) => {
                if col {
                    if lines.len() >= d.table.cols() {
                        return;
                    }
                    let gone: Vec<usize> = lines.iter().map(|c| *c as usize).collect();
                    d.shift(|c| lines.binary_search(&c).err().map(|before| c - before as u32), d.head, |t| t.delete_cols(&gone));
                } else {
                    // The names of a Parquet file's columns stay.
                    let gone: Vec<usize> = lines.iter().map(|r| d.row(*r)).filter(|r| d.shape.is_none() || *r >= d.head as usize).collect();
                    if gone.is_empty() {
                        return;
                    }
                    let names = gone.iter().filter(|r| **r < d.head as usize).count() as u32;
                    d.shift(Some, d.head - names.min(d.head), |t| t.delete_rows(&gone));
                }
                d.look_again();
                d.refilter();
            }
            Data::Book(b) => {
                let name = gridcraft_core::col_to_letters;
                let list = runs(&lines).iter().map(|(a, z)| if col { format!("{}:{}", name(*a), name(*z)) } else { format!("{}:{}", a + 1, z + 1) }).collect::<Vec<_>>();
                let mark = b.mark();
                // The last first, so the others stand where they did.
                for part in list.iter().rev() {
                    if let Err(why) = if col { b.run("home.deleteColumns", json!({"cols": part})) } else { b.run("home.deleteRows", json!({"rows": part})) } {
                        self.say(why, cx);
                        break;
                    }
                }
                if let Some(b) = self.data.book_mut() {
                    b.gather(mark);
                }
            }
        }
        self.copied = None;
        let (r, c) = self.sel.active;
        let first = if col { lines[0] } else { self.shown_row(lines[0]) };
        self.select(if col { r } else { first }, if col { first } else { c }, cx);
        self.after(cx);
    }

    /// The chosen rows or columns once more, after themselves.
    pub(super) fn twice(&mut self, col: bool, cx: &mut Context<Self>) {
        let lines = self.lines(col);
        let Some(last) = lines.last().copied() else { return };
        self.mind();
        match &mut self.data {
            Data::Text(d) => {
                if col {
                    let from: Vec<Vec<String>> = (0..d.table.rows()).map(|r| lines.iter().map(|c| d.table.cell(r, *c as usize).into_owned()).collect()).collect();
                    let (at, n) = (last + 1, lines.len() as u32);
                    d.shift(|c| Some(if c >= at { c + n } else { c }), d.head, |t| t.insert_cols(at as usize, n as usize, |r| from[r].clone()));
                } else {
                    let rows: Vec<Vec<String>> = lines.iter().map(|r| d.table.row(d.row(*r)).into_iter().map(|c| c.into_owned()).collect()).collect();
                    let at = d.row(last) + 1;
                    d.table.insert_rows(at, &rows);
                }
                d.look_again();
                d.refilter();
            }
            Data::Book(b) => {
                let name = gridcraft_core::col_to_letters;
                let (first, n) = (lines[0], last - lines[0] + 1);
                let mark = b.mark();
                let (range, at) = if col { (format!("{}:{}", name(first), name(last)), CellRef::new(0, last + 1)) } else { (format!("{}:{}", first + 1, last + 1), CellRef::new(last + 1, 0)) };
                let _ = n;
                let out = b.run("edit.copy", json!({"range": range})).and_then(|_| b.run("home.insertCopiedCells", json!({"at": at.a1(), "shift": if col { "right" } else { "down" }})));
                b.gather(mark);
                if let Err(why) = out {
                    self.say(why, cx);
                }
            }
        }
        let n = lines.len() as u32;
        let g = if col { Rg { r0: 0, r1: ALL, c0: last + 1, c1: last + n } } else { Rg { r0: last + 1, r1: last + n, c0: 0, c1: ALL } };
        self.sel = Sel { active: (if col { self.sel.active.0 } else { last + 1 }, if col { last + 1 } else { self.sel.active.1 }), anchor: (g.r0, g.c0), head: (last + n, last + n), ranges: vec![g] };
        self.keep_inside();
        self.after(cx);
    }

    /// Whether chosen rows or columns can be carried to another place: not
    /// the rows of a table some of whose rows do not show.
    pub(super) fn can_move(&self, col: bool) -> bool {
        match &self.data {
            Data::Text(d) => col || d.shown.is_none(),
            Data::Book(b) => !b.sheet().is_protected(),
        }
    }

    /// The chosen rows or columns, which stand together, put before `to`.
    pub(super) fn move_lines(&mut self, col: bool, to: u32, cx: &mut Context<Self>) {
        let lines = self.lines(col);
        let (Some(first), Some(last)) = (lines.first().copied(), lines.last().copied()) else { return };
        if (first..=last + 1).contains(&to) || lines.len() as u32 != last - first + 1 {
            return;
        }
        let n = last - first + 1;
        self.mind();
        // Where each line stands after it.
        let now = |c: u32| {
            if (first..=last).contains(&c) {
                if to < first { to + c - first } else { to - n + c - first }
            } else if to < first && (to..first).contains(&c) {
                c + n
            } else if to > last && (last + 1..to).contains(&c) {
                c - n
            } else {
                c
            }
        };
        match &mut self.data {
            Data::Text(d) => {
                if col {
                    let mut order = vec![0usize; d.table.cols()];
                    for c in 0..order.len() {
                        order[now(c as u32) as usize] = c;
                    }
                    d.shift(|c| Some(now(c)), d.head, |t| t.reorder_cols(&order));
                } else {
                    d.table.move_rows(first as usize..last as usize + 1, to as usize);
                }
                d.look_again();
                d.refilter();
            }
            Data::Book(b) => {
                let name = gridcraft_core::col_to_letters;
                let mark = b.mark();
                let out = if col {
                    b.run("sheet.moveColumns", json!({"cols": format!("{}:{}", name(first), name(last)), "before": to}))
                } else {
                    b.run("edit.cut", json!({"range": format!("{}:{}", first + 1, last + 1)})).and_then(|_| b.run("home.insertCopiedCells", json!({"at": CellRef::new(to, 0).a1(), "shift": "down"})))
                };
                b.gather(mark);
                if let Err(why) = out {
                    self.say(why, cx);
                    return;
                }
            }
        }
        let g = if col { Rg { r0: 0, r1: ALL, c0: now(first), c1: now(last) } } else { Rg { r0: now(first), r1: now(last), c0: 0, c1: ALL } };
        let at = if col { (self.sel.active.0, now(first)) } else { (now(first), self.sel.active.1) };
        self.sel = Sel { active: at, anchor: at, head: at, ranges: vec![g] };
        self.copied = None;
        self.after(cx);
    }

    /// The chosen rows or columns one place on.
    fn nudge(&mut self, dr: i64, dc: i64, cx: &mut Context<Self>) {
        let col = dc != 0;
        if !self.can_move(col) {
            return;
        }
        let lines = self.lines(col);
        let n = self.data.dims();
        let (Some(first), Some(last)) = (lines.first().copied(), lines.last().copied()) else { return };
        let head = self.data.text().map_or(0, |d| if col { 0 } else { d.head });
        if dr + dc < 0 && first > head {
            self.move_lines(col, first - 1, cx);
        } else if dr + dc > 0 && last + 1 < if col { n.1 } else { n.0 } && first >= head {
            self.move_lines(col, last + 2, cx);
        }
        self.reveal(self.sel.active);
    }

    /// A column or a row given a size, with the others chosen beside it.
    pub(super) fn set_size(&mut self, col: bool, line: u32, size: f32, cx: &mut Context<Self>) {
        let mut lines = vec![line];
        if self.sel.ranges.iter().any(|g| if col { g.cols() && (g.c0..=g.c1).contains(&line) } else { g.rows() && (g.r0..=g.r1).contains(&line) }) {
            lines = self.lines(col);
        }
        self.mind();
        match &mut self.data {
            Data::Text(d) => {
                for c in lines {
                    d.cols.entry(c).or_default().size = Some(size);
                }
                d.turn += 1;
            }
            Data::Book(b) => {
                let name = gridcraft_core::col_to_letters;
                let list = runs(&lines).iter().map(|(a, z)| if col { format!("{}:{}", name(*a), name(*z)) } else { format!("{}:{}", a + 1, z + 1) }).collect::<Vec<_>>().join(",");
                let out = if col { b.run("home.columnWidth", json!({"cols": list, "width": super::fit::kept(size)})) } else { b.run("home.rowHeight", json!({"rows": list, "height": size / super::fit::DOT})) };
                if let Err(why) = out {
                    self.say(why, cx);
                }
            }
        }
        self.after(cx);
    }

    /// As wide, or as tall, as what is in it.
    pub(super) fn fit(&mut self, col: bool, line: u32, cx: &mut Context<Self>) {
        let mut lines = vec![line];
        if self.sel.ranges.iter().any(|g| if col { g.cols() && (g.c0..=g.c1).contains(&line) } else { g.rows() && (g.r0..=g.r1).contains(&line) }) {
            lines = self.lines(col);
        }
        self.fit_lines(col, lines, cx);
    }

    pub(super) fn fit_lines(&mut self, col: bool, lines: Vec<u32>, cx: &mut Context<Self>) {
        self.mind();
        match &mut self.data {
            Data::Text(d) => {
                d.measure(Some(&lines));
                d.turn += 1;
            }
            Data::Book(b) => {
                if col {
                    b.change("AutoFit Column Width", |wb| {
                        let ix = wb.active_sheet;
                        let Some(sheet) = wb.sheets.get(ix).cloned() else { return false };
                        let wide: Vec<(u32, f32)> = lines.iter().filter_map(|c| Some((*c, super::fit::column(wb, &sheet, *c)?))).collect();
                        if wide.is_empty() {
                            return false;
                        }
                        let sheet = Arc::make_mut(&mut wb.sheets[ix]);
                        for (c, w) in wide {
                            let line = sheet.cols.entry(c).or_default();
                            (line.size, line.hidden) = (Some(w), false);
                        }
                        true
                    });
                } else {
                    let mark = b.mark();
                    for (a, z) in runs(&lines) {
                        let _ = b.run("home.autofitRowHeight", json!({"rows": format!("{}:{}", a + 1, z + 1)}));
                    }
                    b.gather(mark);
                }
            }
        }
        self.after(cx);
    }

    /// The rows put in order of the chosen column.
    pub(super) fn sort(&mut self, down: bool, cx: &mut Context<Self>) {
        let (at, col) = (self.sel.active, self.sel.active.1);
        if self.data.book().is_some() {
            // The block chosen, or the one the cell stands in.
            let g = self.sel.last();
            if !g.one() && !g.cols() && !g.rows() {
                self.run("data.sort", json!({"range": a1(g), "header": false, "keys": [{"column": gridcraft_core::col_to_letters(col), "order": if down { "desc" } else { "asc" }}]}), cx);
            } else {
                let keep = self.sel.clone();
                self.sel = Sel::at(if g.cols() { self.data.book().and_then(|b| b.sheet().used_range()).map_or(0, |u| u.start.row) } else { at.0 }, col);
                self.run(if down { "data.sortDescending" } else { "data.sortAscending" }, json!({}), cx);
                self.sel = keep;
            }
            self.copied = None;
            return;
        }
        let Some(d) = self.data.text() else { return };
        let head = d.head as usize;
        let table = d.table.clone();
        let rev = table.rev();
        let rows: Vec<u32> = (head as u32..table.rows() as u32).collect();
        let work = move || {
            let mut order: Vec<u32> = (0..head as u32).collect();
            order.extend(query::sorted(&table, &rows, &[(col as usize, down)]));
            order
        };
        self.off(rev, cx, work, move |this, order, cx| {
            if let Some(d) = this.data.text_mut() {
                d.table.reorder(order, (at.0 as usize, at.1 as usize));
                d.turn += 1;
                d.refilter();
            }
            this.copied = None;
            this.after(cx);
        });
    }

    /// Work on a copy of the table off the main thread, its answer taken
    /// when the table is still the one it was asked of. One done in a
    /// moment shows in the same frame.
    pub(super) fn off<T: Send + 'static>(&mut self, rev: u64, cx: &mut Context<Self>, work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static) {
        self.busy += 1;
        let job = cx.background_executor().spawn(async move { std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).ok() });
        cx.spawn(async move |this, cx| {
            let out = job.await;
            let _ = this.update(cx, |this, cx| {
                this.busy -= 1;
                if let Some(out) = out.filter(|_| this.data.text().is_none_or(|d| d.table.rev() == rev)) {
                    done(this, out, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn arrow(key: &str) -> (i64, i64) {
    match key {
        "up" => (-1, 0),
        "down" => (1, 0),
        "left" => (0, -1),
        _ => (0, 1),
    }
}

/// Lines in order as the runs they make.
pub(super) fn runs(lines: &[u32]) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for l in lines {
        match out.last_mut() {
            Some((_, z)) if *z + 1 == *l => *z = *l,
            _ => out.push((*l, *l)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{copied, pasted, runs, wants_cell};

    #[test]
    fn what_is_copied_is_pasted_the_same() {
        let rows = vec![vec!["a".to_string(), "5\" pipe".into(), "two\nlines".into()], vec!["".into(), "t\tab".into(), "".into()]];
        assert_eq!(pasted(&copied(&rows)), rows);
        assert_eq!(pasted("a\tb\r\n\r\nc\r\n"), [vec!["a", "b"], vec![""], vec!["c"]]);
        assert_eq!(pasted("\"quoted\" word\tx"), [vec!["\"quoted\" word", "x"]]);
        assert_eq!(pasted("plain"), [vec!["plain"]]);
    }

    #[test]
    fn a_formula_wants_a_cell_after_an_operator() {
        assert!(wants_cell("=", 1) && wants_cell("=SUM(", 5) && wants_cell("=A1+ ", 5));
        assert!(!wants_cell("=A1", 3) && !wants_cell("a+", 2) && !wants_cell("", 0));
    }

    #[test]
    fn lines_make_runs() {
        assert_eq!(runs(&[1, 2, 3, 7, 9, 10]), [(1, 3), (7, 7), (9, 10)]);
    }
}
