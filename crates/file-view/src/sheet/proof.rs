//! The spelling and grammar of the cells in view, and of the cell being
//! written in: the check every file has (`crate::proof`), with a wavy line
//! under the letters it marks. No table has the marks until they are asked for
//! at its foot: names, towns and codes are most of what stands in one, and a
//! sheet of them was red all over. A check asked for (F7, Spelling) reads it
//! whichever way that is.
//!
//! A formula, a number and a cell in a face whose letters are all one width
//! are not read, nor are the names over a table's columns, which are its
//! code's.

use super::*;
use crate::parts::spell::{Speller, Spells};
use crate::parts::translate::{stretches, Stretch, Translates, Translator};
use crate::proof::{self, stays_of, Block, Chosen, Fielded, Marked, Marks, Stays};
use gridcraft_model::Visibility;
use crate::menu::Entry;
use gridcraft_core::CellRef;
use file_core::check::Issue;
use file_core::tongue;

/// A cell, by its sheet, its row and its column.
type Key = (usize, u32, u32);

impl Stays for Key {
    fn stays(&self) -> u64 {
        stays_of(self)
    }
}

/// Words of a workbook, wherever they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Told {
    Cell(Key),
    /// A line of a shape's: its sheet, its number, and where the line begins.
    Shape(usize, u32, usize),
}

impl Stays for Told {
    fn stays(&self) -> u64 {
        match self {
            Told::Cell(key) => key.stays(),
            Told::Shape(ix, id, _) => stays_of((ix, id)),
        }
    }
}

type Of = ((u64, u64, usize), [Vec<std::ops::Range<u32>>; 2], (u32, u32), u64);

#[derive(Default)]
pub(super) struct Proofed {
    marks: Marks<Key>,
    field: Fielded,
    /// The cells and the answers the marks were made for.
    of: Option<Of>,
    /// What was right clicked: a cell's mark, or with no cell the field's.
    menu: Option<(Option<Key>, Marked)>,
    /// The language the file's cells were found to be in, where that is told
    /// from them.
    tongue: Option<tongue::Told>,
}

/// A cell's words, where they are checked.
fn read_in(data: &Data, r: u32, c: u32) -> Option<String> {
    match data {
        Data::Text(d) => (r >= d.head).then(|| data.says(r, c)),
        Data::Book(b) => {
            let (s, at) = (b.sheet(), CellRef::new(r, c));
            if s.show_formulas || s.cell(at).is_none_or(|x| x.formula.is_some()) {
                return None;
            }
            let gridcraft_core::Value::Text(text) = s.value_ref(at)? else { return None };
            Some(text.to_string()).filter(|_| !crate::office_faces::monospaced(&b.style_of(at).font.name))
        }
    }
}

/// What a cell holds with a correction in it; none where its words are
/// others by now. It may begin with the mark that makes it words, which its
/// own words do not show.
fn corrected(data: &Data, r: u32, c: u32, marked: &Marked, with: &str) -> Option<String> {
    corrected_on(data, data.key().2, r, c, marked.issue.range.clone(), &marked.words, with)
}

impl Proofed {
    /// The marks of the words being written.
    pub(super) fn shown(&self) -> &[Issue] {
        self.field.shown()
    }
}

impl SheetPane {
    /// The language the cells are marked in as asked, the file's own choice before
    /// the setting's; none until marks are asked for.
    pub(crate) fn checked_in(&self) -> Option<&'static str> {
        proof::language_of_tables().map(|own| self.tongue.unwrap_or(own))
    }

    /// What was told of them, where it is to be told.
    pub(crate) fn told_in(&self) -> Option<&tongue::Told> {
        self.proofed.tongue.as_ref()
    }

    /// This file's cells are in that language, whatever others are.
    pub(crate) fn speak(&mut self, language: &'static str, cx: &mut Context<Self>) {
        (self.tongue, self.proofed.of) = (Some(language), None);
        cx.notify();
    }

    /// The language of cells asked to be told, by all their words together: one
    /// holds a name or two. Once told it stays, whichever cells are in view.
    fn tell_cells<'a>(&mut self, own: &'static str, words: impl Iterator<Item = &'a str>) -> Option<&'static str> {
        if !proof::is_auto(own) {
            return Some(own);
        }
        if !self.proofed.tongue.as_ref().is_some_and(|t| t.found) {
            let mut all = String::new();
            for w in words.take(400) {
                all.push_str(w);
                all.push('\n');
            }
            self.proofed.tongue = Some(tongue::tell(&[&all], proof::here(), crate::sys::tongue_of).0);
        }
        self.proofed.tongue.as_ref()?.check
    }

    /// The marks of the cells in view brought up to date, and those of the
    /// words being written. Run at every draw; it reads the cells only when
    /// they are others.
    pub(super) fn proof_sync(&mut self, geo: &Geo, cx: &mut Context<Self>) {
        let own = self.checked_in();
        self.proof_field(own, cx);
        let Some(own) = own else {
            if self.proofed.of.take().is_some() {
                self.proofed.marks = Marks::default();
            }
            return;
        };
        let [rows, cols] = self.in_view(geo);
        let of = (self.data.key(), [rows.clone(), cols.clone()], geo.held, proof::rev(cx));
        if self.proofed.of.as_ref() == Some(&of) {
            return;
        }
        let ix = of.0 .2;
        let mut words = Vec::new();
        for r in rows.into_iter().flatten() {
            for c in cols.iter().cloned().flatten() {
                let Some(text) = read_in(&self.data, r, c).filter(|t| t.chars().filter(|c| c.is_alphabetic()).nth(1).is_some()) else { continue };
                words.push(((ix, r, c), text));
            }
        }
        let own = self.tell_cells(own, words.iter().map(|(_, w)| w.as_str()));
        let blocks = own.map(|own| words.into_iter().map(|(at, w)| (at, Block::of(w, own))).collect()).unwrap_or_default();
        self.proofed.of = Some(of);
        self.proofed.marks.look(blocks, |this: &mut Self| &mut this.proofed.marks, cx);
    }

    fn proof_field(&mut self, own: Option<&'static str>, cx: &mut Context<Self>) {
        let at = self.edit.as_ref().map(|e| e.at);
        let code = at.is_none_or(|(r, c)| match &self.data {
            Data::Text(d) => r < d.head,
            Data::Book(b) => crate::office_faces::monospaced(&b.style_of(CellRef::new(r, c)).font.name),
        });
        let field = self.field.clone();
        let own = own.filter(|_| !code && !field.read(cx).value().starts_with('=')).and_then(|own| self.tell_cells(own, std::iter::empty()));
        let looks = self.field_looks(cx);
        let mut held = std::mem::take(&mut self.proofed.field);
        held.dress(looks);
        held.sync(&field, own.map_or(0, proof::stays_of), |_, line| Some(Block::of(line, own?)), |this: &mut Self| &mut this.proofed.field.marks, cx);
        self.proofed.field = held;
    }

    /// The looks of the letters being written, in the bar: the field there has one size of letters. In the cell they are painted as they are (`paint/writing.rs`).
    fn field_looks(&self, cx: &App) -> Vec<gpui_component::input::TextDecoration> {
        use gpui_component::input::TextDecoration;
        let (Some(e), Data::Book(b)) = (&self.edit, &self.data) else { return Vec::new() };
        if self.away() {
            return Vec::new();
        }
        // Over the cell they are painted, and the field nobody sees has no use for them.
        let Some(l) = e.letters.as_ref().filter(|l| l.several() && e.place == Place::Bar) else { return Vec::new() };
        let ground = crate::look::sheet_ground(cx.theme());
        let mut from = 0;
        let mut out = Vec::new();
        for (long, font) in &l.runs {
            let part = from..from + long;
            from += long;
            let Some(f) = font.as_ref() else { continue };
            let ink = super::paint::plain_ink(&f.color, &b.wb().theme).map(|i| super::paint::readable(i, ground));
            let line = |on: bool| on.then(|| UnderlineStyle { thickness: px(1.), color: ink, wavy: false });
            out.push(TextDecoration::new(part, HighlightStyle {
                color: ink,
                font_weight: Some(if f.bold { FontWeight::BOLD } else { FontWeight::NORMAL }),
                font_style: Some(if f.italic { FontStyle::Italic } else { FontStyle::Normal }),
                underline: line(f.underline != gridcraft_model::Underline::None),
                strikethrough: f.strike.then(|| StrikethroughStyle { thickness: px(1.), color: ink }),
                ..Default::default()
            }));
        }
        out
    }

    /// What is marked in a cell that shows `text`: nothing where a format
    /// has it show other words than its own, and only what is on the first
    /// line where that is all that shows.
    pub(super) fn wrong(&self, r: u32, c: u32, text: &str) -> Vec<Issue> {
        let key = (self.data.key().2, r, c);
        let Some(own) = self.proofed.marks.text(&key) else { return Vec::new() };
        let most = if own == text { own.len() } else { text.strip_suffix('…').filter(|t| own.starts_with(t)).map_or(0, str::len) };
        self.proofed.marks.drawn(&key, None).filter(|i| i.range.end <= most).cloned().collect()
    }

    /// The rows of the mark a right click is on, for the head of its cell's
    /// menu: the mark under the pointer, or the cell's first.
    pub(super) fn mark_entries(&mut self, (r, c): (u32, u32), at: Point<Pixels>) -> Vec<Entry> {
        let key = (self.data.key().2, r, c);
        let under = self.under.borrow().iter().find(|(k, b, _)| *k == (r, c) && b.contains(&at)).map(|(_, _, range)| range.clone());
        let all = self.proofed.marks.all(&key);
        let found = under.and_then(|u| all.iter().find(|m| m.issue.range == u)).or(all.first()).cloned();
        let rows = found.as_ref().map(|m| m.entries()).unwrap_or_default();
        self.proofed.menu = found.map(|m| (Some(key), m));
        rows
    }

    /// The field's right click, asked from inside its own update.
    pub(super) fn field_ask(&self, cx: &mut Context<Self>) -> impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static {
        let me = cx.entity().downgrade();
        move |at, window, cx| {
            let me = me.clone();
            window.defer(cx, move |window, cx| {
                let _ = me.update(cx, |this, cx| this.field_asked(at, window, cx));
            });
        }
    }

    /// A right click in the words being written: a mark's menu, or every
    /// field's.
    pub(super) fn field_asked(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        // Unseen over the chosen cell, with nothing being written, the field
        // hears the cell's right click too, and the cell's menu answers it.
        if self.edit.is_none() {
            return;
        }
        let field = self.field.clone();
        let found = match &self.lettered {
            Some(w) => self.proofed.field.at_byte(&field, w.at(at), cx),
            None => self.proofed.field.at(&field, at, cx),
        };
        match found {
            Some(m) => {
                let rows = m.entries();
                self.proofed.menu = Some((None, m));
                self.menu_at = at;
                self.menus.show("sheet", at, rows);
                cx.notify();
            }
            None => proof::field_menu(&field, at, window, cx),
        }
    }

    /// A row of a mark's menu chosen. Whether it was one.
    pub(super) fn proof_act(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((key, marked)) = self.proofed.menu.clone() else { return false };
        match marked.chosen(id, cx) {
            None => return false,
            Some(Chosen::Done(Err(e))) => self.say(proof::unkept(e), cx),
            Some(Chosen::Done(Ok(()))) => {}
            Some(Chosen::Fix(with)) => {
                let r = marked.issue.range.clone();
                match key {
                    None => self.field.update(cx, |s, cx| {
                        if s.value().get(r.clone()) == Some(marked.words.as_str()) {
                            s.replace_bytes(r.clone(), &with, r.start + with.len(), window, cx);
                            s.focus(window, cx);
                        }
                    }),
                    Some((ix, row, col)) if ix == self.data.key().2 => {
                        if let Some(new) = corrected(&self.data, row, col, &marked, &with) {
                            self.put(vec![(row, col, new)], cx);
                        }
                    }
                    Some(_) => {}
                }
            }
        }
        self.proofed.menu = None;
        cx.notify();
        true
    }
}

/// The cells of a sheet and its shapes, from the one showing on through the others: a table of text has its rows alone.
impl Spells for SheetPane {
    type At = Told;

    fn speller(&mut self) -> &mut Speller<Told> {
        &mut self.things.spell
    }

    fn spell_blocks(&mut self, own: &'static str, _: &mut Context<Self>) -> Vec<(Told, Block)> {
        let own = self.tongue.unwrap_or(own);
        let mut all = told(&self.data, own);
        let words: Vec<String> = all.iter().take(400).map(|(_, b)| b.text.clone()).collect();
        match self.tell_cells(own, words.iter().map(String::as_str)) {
            Some(own) => all.iter_mut().for_each(|(_, b)| b.language = own),
            None => all.clear(),
        }
        all
    }

    fn spell_from(&self, blocks: &[(Told, Block)], _: &Window, _: &App) -> (usize, usize) {
        let ix = self.data.key().2;
        if let Some(o) = self.object.filter(|o| o.what == objects::What::Shape) {
            if let Some(n) = blocks.iter().position(|(at, _)| matches!(at, Told::Shape(s, id, _) if (*s, *id) == (ix, o.id))) {
                return (n, 0);
            }
        }
        let (r, c) = self.sel.active;
        // The cells of a sheet come before its shapes, and its shapes before the next sheet.
        let past = |at: &Told| match at {
            Told::Cell(key) => *key >= (ix, r, c),
            Told::Shape(s, ..) => *s >= ix,
        };
        (blocks.iter().position(|(at, _)| past(at)).unwrap_or(0), 0)
    }

    fn spell_go(&mut self, at: &Told, _: std::ops::Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let (Told::Cell((ix, ..)) | Told::Shape(ix, ..)) = *at;
        if self.data.book().is_some_and(|b| b.ix() != ix) {
            self.show_sheet(ix, window, cx);
        }
        let cell = match *at {
            Told::Cell((_, r, c)) => {
                self.choose_object(None, cx);
                Some((r, c))
            }
            Told::Shape(_, id, _) => {
                self.choose_object(Some(objects::Object { what: objects::What::Shape, id }), cx);
                self.data.book().and_then(|b| Some(b.sheet().shapes.iter().find(|s| s.id == id)?.anchor.cell)).map(|c| (c.row, c.col))
            }
        };
        let Some((r, c)) = cell else { return };
        if matches!(at, Told::Cell(_)) {
            self.sel = Sel::at(r, c);
            self.keep_inside();
            self.side_again();
        }
        self.look_at((r, c));
        cx.notify();
    }

    fn spell_spot(&mut self, _: &Window, _: &App) -> Option<Bounds<Pixels>> {
        let (geo, all) = (self.geo(), self.frame.get());
        let own = match self.object {
            Some(o) => self.object_box(&geo, o)?,
            None => self.cell_box(&geo, self.sel.active.0, self.sel.active.1),
        };
        let own = Bounds::new(all.origin + own.origin, own.size).intersect(&all);
        (own.size.width > px(0.) && own.size.height > px(0.)).then_some(own)
    }

    fn spell_change(&mut self, these: Vec<(Told, Marked)>, with: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.write_told("Spelling", these.into_iter().map(|(at, m)| ((at, m.issue.range), m.words, with.to_string())).collect(), window, cx)
    }

    fn spell_say(&mut self, words: String, wrong: bool, cx: &mut Context<Self>) {
        if wrong { self.say(words, cx) } else { self.tell(words, cx) }
    }
}

/// Words of a table or a workbook, and which of them.
pub type Stood = (Told, std::ops::Range<usize>);

impl Translates for SheetPane {
    type Place = Stood;

    fn translator(&mut self) -> &mut Translator<Stood> {
        &mut self.things.turn
    }

    /// The words of the cells chosen, or of the shape. Of one cell with none in it, the sheet's.
    fn to_turn(&mut self, _: &Window, _: &mut Context<Self>) -> (Vec<Stretch<Stood>>, bool) {
        let ix = self.data.key().2;
        let all: Vec<(Told, String)> = told(&self.data, "en-US").into_iter().map(|(at, b)| (at, b.text)).filter(|(at, _)| matches!(at, Told::Cell((s, ..)) | Told::Shape(s, ..) if *s == ix)).collect();
        let shape = self.object.filter(|o| o.what == objects::What::Shape).map(|o| o.id);
        let chosen = |at: &Told| match (at, shape) {
            (Told::Shape(_, id, _), Some(own)) => *id == own,
            (Told::Cell((_, r, c)), None) => self.sel.ranges.iter().any(|g| (g.r0..=g.r1).contains(r) && (g.c0..=g.c1).contains(c)),
            _ => false,
        };
        let mut some: Vec<(Told, String)> = all.iter().filter(|(at, _)| chosen(at)).cloned().collect();
        let one = self.sel.ranges.iter().all(|g| (g.r0, g.c0) == (g.r1, g.c1)) && self.sel.ranges.len() < 2;
        let whole = some.is_empty() && shape.is_none() && one;
        if whole {
            some = all;
        }
        let words = some.into_iter().flat_map(|(at, text)| stretches(&text, 0..text.len()).into_iter().map(move |r| Stretch { words: text[r.clone()].to_string(), at: (at, r) }).collect::<Vec<_>>()).collect();
        (words, whole)
    }

    fn turned_put(&mut self, new: Vec<(Stretch<Stood>, String)>, _: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.write_told("Translate", new.into_iter().map(|(s, words)| (s.at, s.words, words)).collect(), window, cx);
    }

    fn turn_say(&mut self, words: String, cx: &mut Context<Self>) {
        self.say(words, cx);
    }
}

impl SheetPane {
    /// New words in the place of old ones, in cells and shapes of any sheet, as one step to undo. Whether they are there.
    fn write_told(&mut self, label: &str, these: Vec<(Stood, String, String)>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.commit(None, window, cx) {
            return false;
        }
        let ix = self.data.key().2;
        // A cell with several of them is written once, the last put in first.
        let mut cells: Vec<(Key, String)> = Vec::new();
        let mut shapes: Vec<(usize, u32, std::ops::Range<usize>, String, String)> = Vec::new();
        for ((at, r), was, with) in these.into_iter().rev() {
            match at {
                Told::Cell(key @ (s, row, c)) => match cells.iter_mut().find(|(k, _)| *k == key) {
                    // What is before this one is as it was.
                    Some((_, holds)) => {
                        if let Some(from) = lead(&self.data, s, row, c) {
                            holds.replace_range(from + r.start..from + r.end, &with);
                        }
                    }
                    None => cells.extend(corrected_on(&self.data, s, row, c, r, &was, &with).map(|new| (key, new))),
                },
                Told::Shape(s, id, line) => shapes.push((s, id, line + r.start..line + r.end, was, with)),
            }
        }
        if cells.is_empty() && shapes.is_empty() {
            return false;
        }
        if shapes.is_empty() && cells.iter().all(|((s, ..), _)| *s == ix) {
            return self.put(cells.into_iter().map(|((_, r, c), v)| (r, c, v)).collect(), cx);
        }
        self.mind();
        let Some(b) = self.data.book_mut() else { return false };
        let mark = b.mark();
        let mut wrong = None;
        for ((s, r, c), v) in cells {
            if b.ix() != s {
                let _ = b.run("sheet.activate", serde_json::json!({ "sheet": s }));
            }
            if let Err(why) = b.run("cell.set", serde_json::json!({"cell": CellRef::new(r, c).a1(), "input": v})) {
                wrong = Some(why);
            }
        }
        if b.ix() != ix {
            let _ = b.run("sheet.activate", serde_json::json!({ "sheet": ix }));
        }
        let shut = shapes.iter().any(|(s, ..)| b.wb().sheets.get(*s).is_some_and(|s| s.is_protected()));
        b.change(label, |wb| {
            let mut done = false;
            for (s, id, r, was, with) in &shapes {
                let Some(shape) = wb.sheets.get_mut(*s).filter(|s| !s.is_protected()).map(Arc::make_mut).and_then(|s| s.shapes.iter_mut().find(|x| x.id == *id)) else { continue };
                if shape.text.get(r.clone()) == Some(was.as_str()) {
                    shape.text.replace_range(r.clone(), with);
                    done = true;
                }
            }
            done
        });
        b.gather(mark);
        self.after(cx);
        if let Some(why) = wrong.or_else(|| shut.then(|| t("This sheet is protected.").into())) {
            self.say(why, cx);
            return false;
        }
        true
    }
}

/// Every word of a table or a workbook that is checked, in the order they are read. A sheet that is hidden has none.
fn told(data: &Data, own: &'static str) -> Vec<(Told, Block)> {
    let read = |text: &str| text.chars().filter(|c| c.is_alphabetic()).nth(1).is_some();
    let mut out = Vec::new();
    let b = match data {
        Data::Text(d) => {
            for r in d.head..d.rows() {
                for c in 0..d.table.cols() as u32 {
                    let text = data.says(r, c);
                    if read(&text) {
                        out.push((Told::Cell((0, r, c)), Block::of(text, own)));
                    }
                }
            }
            return out;
        }
        Data::Book(b) => b,
    };
    for (ix, s) in b.wb().sheets.iter().enumerate().filter(|(_, s)| s.visibility == Visibility::Visible) {
        for (at, _) in s.cells.iter().filter(|(_, cell)| cell.formula.is_none()) {
            let Some(gridcraft_core::Value::Text(text)) = s.value_ref(at) else { continue };
            if read(text) && !crate::office_faces::monospaced(&b.wb().styles.get(s.style_id(at)).font.name) {
                out.push((Told::Cell((ix, at.row, at.col)), Block::of(text.to_string(), own)));
            }
        }
        for shape in s.shapes.iter().filter(|x| !s.tags.get(&x.id).is_some_and(|t| t.hidden)) {
            let mut at = 0;
            for line in shape.text.split('\n') {
                if read(line) {
                    out.push((Told::Shape(ix, shape.id, at), Block::of(line, own)));
                }
                at += line.len() + 1;
            }
        }
    }
    out
}

/// Where a cell's own words begin in what it holds.
fn lead(data: &Data, ix: usize, r: u32, c: u32) -> Option<usize> {
    let (holds, text) = words_on(data, ix, r, c)?;
    holds.ends_with(&text).then(|| holds.len() - text.len())
}

/// What a cell of any sheet holds, and its words.
fn words_on(data: &Data, ix: usize, r: u32, c: u32) -> Option<(String, String)> {
    let text = match data {
        Data::Text(_) => data.says(r, c),
        Data::Book(b) => match b.wb().sheets.get(ix)?.value_ref(CellRef::new(r, c))? {
            gridcraft_core::Value::Text(text) => text.to_string(),
            _ => return None,
        },
    };
    Some((data.holds_on(ix, r, c), text))
}

fn corrected_on(data: &Data, ix: usize, r: u32, c: u32, at: std::ops::Range<usize>, was: &str, with: &str) -> Option<String> {
    let (mut holds, text) = words_on(data, ix, r, c)?;
    if !holds.ends_with(&text) || text.get(at.clone()) != Some(was) {
        return None;
    }
    let from = holds.len() - text.len();
    holds.replace_range(from + at.start..from + at.end, with);
    Some(holds)
}

#[cfg(test)]
mod tests {
    use super::*;
    // Not the toolkit's own of the name.
    use core::prelude::v1::test;
    use file_core::check::Kind;
    use serde_json::json;

    fn mark(text: &str, words: &str) -> Marked {
        let at = text.find(words).unwrap();
        Marked { issue: Issue { range: at..at + words.len(), kind: Kind::Spelling, message: String::new(), fixes: Vec::new(), rule: String::new() }, words: words.into(), language: "en-US" }
    }

    #[test]
    fn words_are_read_and_formulas_and_code_are_not() {
        let mut d = Data::new(data::blank(Path::new("a.xlsx"))).0;
        d.put(vec![(0, 0, "A tset of it".into()), (1, 0, "=\"a \"&\"tset\"".into()), (2, 0, "12".into()), (3, 0, "improt this".into()), (4, 0, "'007 agnet".into())]).unwrap();
        let Data::Book(b) = &mut d else { panic!() };
        b.run("home.fontName", json!({"range": "A4", "name": "Consolas"})).unwrap();
        let read: Vec<Option<String>> = (0..6).map(|r| read_in(&d, r, 0)).collect();
        assert_eq!(read, [Some("A tset of it".into()), None, None, None, Some("007 agnet".into()), None]);
        assert_eq!(corrected(&d, 0, 0, &mark("A tset of it", "tset"), "test").as_deref(), Some("A test of it"));
        assert!(corrected(&d, 4, 0, &mark("007 agnet", "agnet"), "agent").unwrap().ends_with("007 agent"));
        // The cell is another by now.
        assert_eq!(corrected(&d, 0, 0, &mark("xA tset of it", "tset"), "test"), None);
    }

    #[test]
    fn the_names_over_a_table_are_not_read() {
        let d = Data::new(data::of_text("nmae,note\na,a tset\n".into(), "csv", Default::default())).0;
        assert_eq!((read_in(&d, 0, 0), read_in(&d, 1, 1)), (None, Some("a tset".into())));
    }
}
