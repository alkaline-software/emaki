//! The spelling and grammar of the cells in view, and of the cell being
//! written in: the check every file has (`crate::proof`), with a wavy line
//! under the letters it marks.
//!
//! A formula, a number and a cell in a face whose letters are all one width
//! are not read, nor are the names over a table's columns, which are its
//! code's.

use super::*;
use crate::proof::{self, Block, Chosen, Fielded, Marked, Marks};
use crate::menu::Entry;
use gridcraft_core::CellRef;
use file_core::check::Issue;

/// A cell, by its sheet, its row and its column.
type Key = (usize, u32, u32);

type Of = ((u64, u64, usize), [std::ops::Range<u32>; 2], (u32, u32), u64);

#[derive(Default)]
pub(super) struct Proofed {
    marks: Marks<Key>,
    field: Fielded,
    /// The cells and the answers the marks were made for.
    of: Option<Of>,
    /// What was right clicked: a cell's mark, or with no cell the field's.
    menu: Option<(Option<Key>, Marked)>,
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
    let (mut holds, text, at) = (data.holds(r, c), read_in(data, r, c)?, marked.issue.range.clone());
    if !holds.ends_with(&text) || text.get(at.clone()) != Some(marked.words.as_str()) {
        return None;
    }
    let from = holds.len() - text.len();
    holds.replace_range(from + at.start..from + at.end, with);
    Some(holds)
}

impl SheetPane {
    /// The marks of the cells in view brought up to date, and those of the
    /// words being written. Run at every draw; it reads the cells only when
    /// they are others.
    pub(super) fn proof_sync(&mut self, geo: &Geo, cx: &mut Context<Self>) {
        let own = proof::language(cx);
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
        let mut blocks = Vec::new();
        for r in (0..geo.held.0).chain(rows) {
            for c in (0..geo.held.1).chain(cols.clone()) {
                let Some(text) = read_in(&self.data, r, c).filter(|t| t.chars().filter(|c| c.is_alphabetic()).nth(1).is_some()) else { continue };
                blocks.push(((ix, r, c), Block::of(text, own)));
            }
        }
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
        let own = own.filter(|_| !code && !field.read(cx).value().starts_with('='));
        let mut held = std::mem::take(&mut self.proofed.field);
        held.sync(&field, own.map_or(0, |_| 1), |_, line| Some(Block::of(line, own?)), |this: &mut Self| &mut this.proofed.field.marks, cx);
        self.proofed.field = held;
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
        match self.proofed.field.at(&field, at, cx) {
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
