//! The looks of letters inside a cell while it is written in: which stretch of the words has which font, kept in step with the field as it is typed in, and changed by the tools that change a font, for the letters chosen alone. With none chosen a tool says how what is typed next looks. They go into the cell with its words.

use std::ops::Range;

use gridcraft_core::{CellRef, Value};
use gridcraft_engine::cmd::format::dressed;
use gridcraft_model::{Font, Underline, VertAlign};

use super::data::BookData;
use super::*;

/// How long each stretch of the words is, and its font where that is not the cell's.
pub(super) type Runs = Vec<(usize, Option<Font>)>;

/// As many texts are remembered for an undo to have its looks again.
const PAST: usize = 200;
/// And as many stretches in them together.
const PAST_RUNS: usize = 20_000;

#[derive(Clone, Default, PartialEq)]
pub(super) struct Letters {
    pub runs: Runs,
    text: String,
    /// What of them is chosen.
    chosen: Range<usize>,
    /// A tool gave them another look.
    pub changed: bool,
    /// The look of what is typed next, and where, once a tool said it.
    next: Option<(usize, Option<Font>)>,
    /// The texts there were with their looks, for one that comes back by an undo.
    past: Vec<(String, Runs)>,
    /// The looks a tool changed, newest last, and those an undo took back.
    done: Vec<(String, Runs)>,
    undone: Vec<(String, Runs)>,
    /// The next change of the text is an undo's.
    turning: bool,
}

thread_local! {
    /// The letters copied or cut last inside a cell, with their looks: put back in one, they have them still.
    static TAKEN: RefCell<Option<(String, Runs)>> = const { RefCell::new(None) };
}

/// Cuts the run a place is in at that place, and says which run begins there.
fn cut(runs: &mut Runs, at: usize) -> usize {
    let mut from = 0;
    for n in 0..runs.len() {
        let long = runs[n].0;
        if at <= from {
            return n;
        }
        if at < from + long {
            let font = runs[n].1.clone();
            runs[n].0 = at - from;
            runs.insert(n + 1, (from + long - at, font));
            return n + 1;
        }
        from += long;
    }
    runs.len()
}

/// Neighbors that look alike are one, and what has no letters is gone.
fn joined(runs: &mut Runs) {
    runs.retain(|r| r.0 > 0);
    runs.dedup_by(|b, a| {
        let same = a.1 == b.1;
        if same {
            a.0 += b.0;
        }
        same
    });
}

impl Letters {
    /// The looks `runs` of the words as they are opened, `text` in the field: it may begin with the mark that makes a figure words.
    pub fn of(mut runs: Runs, text: &str) -> Letters {
        let long: usize = runs.iter().map(|r| r.0).sum();
        if long + 1 == text.len() && text.starts_with('\'') {
            runs.insert(0, (1, None));
        } else if long != text.len() {
            runs = vec![(text.len(), None)];
        }
        joined(&mut runs);
        Letters { runs, text: text.into(), chosen: text.len()..text.len(), ..Default::default() }
    }

    /// Whether any of them looks other than the cell does.
    pub fn several(&self) -> bool {
        self.runs.iter().any(|r| r.1.is_some())
    }

    fn look_of(&self, at: usize) -> Option<Font> {
        let mut from = 0;
        self.runs.iter().find(|r| { from += r.0; at < from }).or(self.runs.last()).and_then(|r| r.1.clone())
    }

    /// The field as it is now. What is new looks as what it took the place of did, or as what stands before it.
    pub fn follow(&mut self, text: &str, chosen: Range<usize>) {
        if text != self.text {
            // A long cell of many looks weighs more at each key.
            while self.past.len() >= PAST || self.past.iter().map(|p| p.1.len()).sum::<usize>() > PAST_RUNS {
                self.past.remove(0);
            }
            self.past.push((std::mem::replace(&mut self.text, text.into()), self.runs.clone()));
            let back = std::mem::take(&mut self.turning).then(|| self.past.iter().rev().find(|p| p.0 == text).map(|p| p.1.clone())).flatten();
            match back {
                Some(runs) => self.runs = runs,
                None => self.splice(chosen.end),
            }
            (self.next, self.chosen) = (None, chosen);
        } else if chosen != self.chosen {
            self.chosen = chosen;
            self.next = None;
        }
    }

    /// The runs after a change that ended at `caret`.
    fn splice(&mut self, caret: usize) {
        let (old, new) = (self.past.last().map(|p| p.0.clone()).unwrap_or_default(), self.text.clone());
        let after = new.get(caret..).filter(|t| old.ends_with(t)).map(str::len);
        let tail = after.unwrap_or_else(|| old.chars().rev().zip(new.chars().rev()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum());
        let most = old.len().min(new.len()) - tail;
        let mut head = 0;
        for (a, b) in old.chars().zip(new.chars()) {
            if a != b || head + a.len_utf8() > most {
                break;
            }
            head += a.len_utf8();
        }
        let (to, more) = (old.len() - tail, new.len() - tail - head);
        let look = match self.next.take().filter(|n| n.0 == head) {
            Some((_, look)) => look,
            None if to > head => self.look_of(head),
            None => self.look_of(head.saturating_sub(1)),
        };
        let from = cut(&mut self.runs, head);
        let end = cut(&mut self.runs, to);
        let taken = TAKEN.with_borrow(|t| t.as_ref().filter(|t| t.0 == new[head..head + more]).map(|t| t.1.clone()));
        self.runs.splice(from..end, taken.unwrap_or_else(|| vec![(more, look)]));
        joined(&mut self.runs);
    }

    /// Those chosen are copied, or cut.
    fn take(&self) {
        let mut runs = self.runs.clone();
        let end = cut(&mut runs, self.chosen.end);
        runs.truncate(end);
        let from = cut(&mut runs, self.chosen.start);
        let words = self.text.get(self.chosen.clone()).unwrap_or_default().to_string();
        // One letter alone is as likely typed.
        TAKEN.set(Some((words, runs.split_off(from))).filter(|t| t.0.chars().count() > 1 && t.1.iter().any(|r| r.1.is_some())));
    }

    /// How those chosen look together, in a cell whose own font is `own`: a mark is on where all have it, and the face, the size and the color are the first one's.
    pub fn now(&self, own: &Font) -> Font {
        if self.chosen.is_empty() {
            let look = self.next.as_ref().map(|n| n.1.clone()).unwrap_or_else(|| self.look_of(self.chosen.start.saturating_sub(1)));
            return look.unwrap_or_else(|| own.clone());
        }
        let mut from = 0;
        let mut all = self.runs.iter().filter_map(|r| {
            let at = from..from + r.0;
            from += r.0;
            (at.start < self.chosen.end && at.end > self.chosen.start).then(|| r.1.as_ref().unwrap_or(own))
        });
        let mut out = all.next().unwrap_or(own).clone();
        for f in all {
            out.bold &= f.bold;
            out.italic &= f.italic;
            out.strike &= f.strike;
            if out.underline != f.underline {
                out.underline = Underline::None;
            }
            if out.vert != f.vert {
                out.vert = VertAlign::Baseline;
            }
        }
        out
    }

    /// One of the font's commands on those chosen, or on what is typed next. Whether it was one.
    pub fn dress(&mut self, own: &Font, id: &str, params: &serde_json::Value) -> bool {
        let cur = self.now(own);
        let give = |f: Option<&Font>| dressed(f.unwrap_or(own), &cur, id, params).map(|f| Some(f).filter(|f| f != own));
        if self.chosen.is_empty() {
            let Some(look) = give(Some(&cur)) else { return false };
            self.next = Some((self.chosen.start, look));
            return true;
        }
        let was = self.runs.clone();
        let from = cut(&mut self.runs, self.chosen.start);
        let end = cut(&mut self.runs, self.chosen.end);
        for r in &mut self.runs[from..end] {
            match give(r.1.as_ref()) {
                Some(look) => r.1 = look,
                None => {
                    self.runs = was;
                    return false;
                }
            }
        }
        joined(&mut self.runs);
        if self.runs != was {
            self.done.push((self.text.clone(), was));
            self.undone.clear();
            self.changed = true;
        }
        true
    }

    /// An undo, or with `forward` what it took back. Whether it was a look's; where it is the field's, the text it brings has the looks it had.
    pub fn back(&mut self, forward: bool) -> bool {
        let (from, to) = if forward { (&mut self.undone, &mut self.done) } else { (&mut self.done, &mut self.undone) };
        match from.pop_if(|s| s.0 == self.text) {
            Some((text, runs)) => {
                to.push((text, std::mem::replace(&mut self.runs, runs)));
                true
            }
            None => {
                self.turning = true;
                false
            }
        }
    }

    /// The looks as they go into the cell with `words`, which the mark before them is no part of.
    pub fn given(&self, words: &str) -> Runs {
        let mut runs = self.runs.clone();
        if words.starts_with('\'') {
            let n = cut(&mut runs, 1);
            runs.drain(..n);
        }
        runs
    }
}

/// The commands of a font, which letters inside a cell can be given.
fn of_font(id: &str) -> bool {
    ["bold", "italic", "strikethrough", "underline", "doubleUnderline", "superscript", "subscript", "fontName", "fontSize", "increaseFontSize", "decreaseFontSize", "fontColor"].iter().any(|n| id.strip_prefix("home.") == Some(*n))
}

impl SheetPane {
    /// The looks of the words being written, where letters of them can have their own: not in a formula, nor in a figure.
    pub(super) fn letters(&self) -> Option<&Letters> {
        self.edit.as_ref().filter(|e| e.on == self.data.key().2)?.letters.as_ref().filter(|l| !l.text.starts_with('=') && l.text.trim().parse::<f64>().is_err())
    }

    /// The field typed in, or others of its letters chosen.
    pub(super) fn letters_follow(&mut self, cx: &mut Context<Self>) {
        let field = self.field.read(cx);
        let (text, chosen) = (field.value(), field.selected_range());
        let Some(l) = self.edit.as_mut().and_then(|e| e.letters.as_mut()) else { return };
        let was = (l.chosen.clone(), l.next.is_some());
        l.follow(&text, chosen);
        // The tools say how those chosen look.
        if (l.several() || was.1) && was.0 != l.chosen {
            cx.notify();
        }
    }

    /// Whether a tool, by its id, or a row of a menu changes the letters and leaves the cell being written in.
    pub(super) fn letters_take(&self, id: &str) -> bool {
        let tool = ["sheet-font", "sheet-size", "sheet-bold", "sheet-italic", "sheet-underline", "sheet-underline-kinds", "sheet-ink", "sheet-larger", "sheet-smaller", "sheet-effects", "bold", "italic", "underline", "strike"].contains(&id);
        (tool || of_font(crate::ribbon::command(id).map_or("", |c| c.0))) && self.letters().is_some()
    }

    /// One of the workbook's commands, taken by the letters of the cell being written in. Whether it was; any other finds the cell written.
    pub(super) fn letters_dress(&mut self, id: &str, params: &serde_json::Value, cx: &mut Context<Self>) -> bool {
        if self.edit.is_none() || !of_font(id) || params.get("range").is_some() {
            return false;
        }
        self.letters_follow(cx);
        let own = self.data.book().zip(self.edit.as_ref()).map(|(b, e)| b.style_of(CellRef::new(e.at.0, e.at.1)).font.clone());
        if self.letters().is_none() {
            self.finish(cx);
            return false;
        }
        let Some((own, l)) = own.zip(self.edit.as_mut().and_then(|e| e.letters.as_mut())) else { return false };
        let done = l.dress(&own, id, params);
        if done {
            cx.emit(SheetEvent::Dirty);
            cx.notify();
        }
        done
    }

    /// Letters copied or cut in the cell being written in keep their looks for where they are put.
    pub(super) fn letters_copy(&mut self, cx: &mut Context<Self>) {
        self.letters_follow(cx);
        if let Some(l) = self.letters().filter(|l| !l.chosen.is_empty()) {
            l.take();
        }
    }

    /// The undo and the redo of the letters' looks, before the field's own. Whether it was theirs.
    pub(super) fn letters_back(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        self.letters_follow(cx);
        let done = self.edit.as_mut().and_then(|e| e.letters.as_mut()).is_some_and(|l| l.back(forward));
        if done {
            cx.notify();
        }
        done
    }

    /// The looks go into the cells `words` were written in.
    pub(super) fn letters_in(&mut self, cells: &[(u32, u32)], words: &str, letters: Option<Letters>, cx: &mut Context<Self>) {
        let Some((l, b)) = letters.zip(self.data.book_mut()) else { return };
        if words.starts_with('=') || !l.changed && !l.several() {
            return;
        }
        let cells: Vec<_> = cells.iter().map(|c| CellRef::new(c.0, c.1)).collect();
        b.lettered(&cells, &l.given(words));
        self.after(cx);
    }
}

impl BookData {
    /// The words of cells just written given their looks, in the step that wrote them.
    pub fn lettered(&mut self, cells: &[CellRef], looks: &Runs) {
        // As it was before that step: the runs there go on as their file has them.
        let Some(was) = self.doc().undo.last().map(|h| h.wb.clone()) else { return };
        let ix = self.ix();
        if let Some(d) = self.session.active_mut() {
            gridcraft_xlsx::lettered(&mut d.wb, &was, cells, looks);
            let sheet = d.wb.sheets[ix].clone();
            let rich = gridcraft_xlsx::rich(&d.wb);
            let rows: std::collections::BTreeSet<u32> = cells.iter().map(|c| c.row).filter(|r| sheet.rows.get(r).is_none_or(|i| !i.custom)).collect();
            let tall = rows.into_iter().map(|r| (r, super::fit::row(&d.wb, &sheet, r, &rich))).collect();
            super::fit::give(&mut d.wb, ix, tall);
        }
        self.turned();
    }

    /// The runs of the words of a cell just opened, for its field.
    pub(super) fn letters_at(&self, at: CellRef, held: &str) -> Letters {
        let words = matches!(self.sheet().value_ref(at), Some(Value::Text(_)));
        Letters::of(if words { self.runs(at).to_vec() } else { vec![] }, held)
    }
}

#[cfg(test)]
mod tests {
    // gpui has a `test` of its own.
    use core::prelude::v1::test;

    use serde_json::json;

    use super::*;

    fn looks(l: &Letters) -> Vec<(usize, bool, bool)> {
        l.runs.iter().map(|(n, f)| (*n, f.as_ref().is_some_and(|f| f.bold), f.as_ref().is_some_and(|f| f.vert != VertAlign::Baseline))).collect()
    }

    #[test]
    fn a_tool_changes_the_letters_chosen_alone() {
        let own = Font::default();
        let mut l = Letters::of(vec![], "x2 and y2");
        l.follow("x2 and y2", 1..2);
        assert!(l.dress(&own, "home.superscript", &json!({})) && l.changed);
        assert_eq!(looks(&l), [(1, false, false), (1, false, true), (7, false, false)]);
        assert_eq!(l.now(&own).vert, VertAlign::Superscript);
        // Over some that have it and some that have not, all are given it.
        l.follow("x2 and y2", 0..2);
        l.dress(&own, "home.bold", &json!({}));
        l.follow("x2 and y2", 0..6);
        assert!(!l.now(&own).bold);
        l.dress(&own, "home.bold", &json!({}));
        assert_eq!(looks(&l), [(1, true, false), (1, true, true), (4, true, false), (3, false, false)]);
        // And back as they were, a step at a time.
        assert!(l.back(false) && l.back(false) && l.back(false) && !l.back(false));
        assert!(!l.several());
        assert!(l.back(true) && l.several());
        // No look of the font's own is none.
        assert!(!l.dress(&own, "home.wrapText", &json!({})));
    }

    #[test]
    fn what_is_typed_has_the_look_of_where_it_is() {
        let own = Font::default();
        let bold = Some(Font { bold: true, ..own.clone() });
        let mut l = Letters::of(vec![(2, bold), (2, None)], "aaaa");
        // The same letter again and again: the caret says which is new.
        l.follow("aaaaa", 1..1);
        assert_eq!(looks(&l), [(3, true, false), (2, false, false)]);
        l.follow("aaaaaa", 6..6);
        assert_eq!(looks(&l), [(3, true, false), (3, false, false)]);
        // A look asked for with nothing chosen is that of what comes.
        l.dress(&own, "home.superscript", &json!({}));
        assert_eq!(looks(&l).len(), 2);
        l.follow("aaaaaa2", 7..7);
        l.follow("aaaaaa23", 8..8);
        assert_eq!(looks(&l), [(3, true, false), (3, false, false), (2, false, true)]);
        // Taken out, and brought back by an undo as it was.
        l.follow("aaaaaa", 6..6);
        l.back(false);
        l.follow("aaaaaa23", 8..8);
        assert_eq!(looks(&l).last(), Some(&(2, false, true)));
        // Written over, it looks as what was there did.
        l.follow("aaaaaa中", 9..9);
        assert_eq!(looks(&l).last(), Some(&(3, false, true)));
        // Copied, they are put elsewhere as they were.
        let mut l = Letters::of(vec![(2, None), (2, Some(Font { bold: true, ..own.clone() })), (1, None)], "abcde");
        l.follow("abcde", 1..4);
        l.take();
        l.follow("abcdebcd", 8..8);
        assert_eq!(looks(&l), [(2, false, false), (2, true, false), (2, false, false), (2, true, false)]);
        TAKEN.set(None);
        // The mark that makes a figure words is no part of them.
        let l = Letters::of(vec![(1, None), (1, Some(Font { bold: true, ..own }))], "'12");
        assert_eq!((l.runs.len(), l.given("'12").iter().map(|r| r.0).collect::<Vec<_>>()), (2, vec![1, 1]));
    }

    #[test]
    fn letters_go_into_the_cell_and_its_file() {
        use gridcraft_engine::DocState;
        let mut b = BookData::new(DocState::new(gridcraft_model::Workbook::new(), None, String::new()));
        let at = CellRef::new(0, 0);
        let own = b.style_of(at).font.clone();
        let (high, large) = (Font { vert: VertAlign::Superscript, ..own.clone() }, Font { size: 30., ..own.clone() });
        b.run("cell.set", json!({"cell": "A1", "input": "x2 y"})).unwrap();
        b.lettered(&[at], &vec![(1, None), (1, Some(high.clone())), (1, None), (1, Some(large.clone()))]);
        let had = b.runs(at);
        assert_eq!(*had, [(1, None), (1, Some(high)), (1, None), (1, Some(large))]);
        assert!(b.sheet().rows.get(&0).and_then(|r| r.size).is_some_and(|h| h > 40.), "its row is as tall as its largest");
        // The words and their looks are one step.
        assert_eq!(b.doc().undo.len(), 1);
        let bytes = gridcraft_engine::io::save_bytes(b.wb(), "a.xlsx").unwrap();
        let (wb, _) = gridcraft_engine::io::open_bytes("a.xlsx", &bytes).unwrap();
        assert_eq!(BookData::new(DocState::new(wb, None, String::new())).runs(at), had);
        // The looks alone are changed: a step too, and all of one look is the cell's.
        b.run("cell.set", json!({"cell": "A1", "input": "x2 y"})).unwrap();
        b.lettered(&[at], &vec![(4, Some(Font { bold: true, ..own }))]);
        assert!(b.runs(at).is_empty() && b.style_of(at).font.bold && b.doc().undo.len() == 2);
        b.run("edit.undo", json!({})).unwrap();
        assert_eq!(b.runs(at), had);
        // They are read once, whatever else in the workbook is changed.
        let read = b.runs(at);
        b.run("cell.set", json!({"cell": "C9", "input": "5"})).unwrap();
        assert!(std::rc::Rc::ptr_eq(&read, &b.runs(at)));
        // What is still being written goes into a draft so.
        let typed = crate::sheet::data::Typed { at: (0, 1), words: "'12".into(), looks: Letters::of(vec![(1, None), (1, had[1].1.clone())], "'12").given("'12") };
        let wb = crate::sheet::data::with_words(b.wb(), &typed);
        assert_eq!(gridcraft_xlsx::runs(&wb).values().filter(|r| r.len() == 2).count(), 1);
    }
}
