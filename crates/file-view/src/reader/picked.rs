//! Pages chosen among the small ones, beside the pages or on the contact sheet, and what is done to all of them at once: turned, carried, copied, taken out, saved as a file and printed. They are known by their leaves, so they stay chosen wherever they go.

use std::collections::BTreeSet;

use file_core::pdf_marks::{self as pdf, Base, Edits};

use super::*;
use crate::widgets::swallow_click;

#[derive(Default)]
pub(super) struct Picked {
    leaves: BTreeSet<u32>,
    /// The one a run is chosen from, and the one it goes to.
    from: Option<u32>,
    to: Option<u32>,
}

impl Picked {
    pub(super) fn is_empty(&self) -> bool {
        self.leaves.is_empty()
    }

    pub(super) fn len(&self) -> usize {
        self.leaves.len()
    }

    pub(super) fn has(&self, leaf: u32) -> bool {
        self.leaves.contains(&leaf)
    }

    pub(super) fn clear(&mut self) -> bool {
        let had = !self.leaves.is_empty();
        *self = Picked::default();
        had
    }

    fn only(&mut self, leaves: impl IntoIterator<Item = u32>) {
        self.leaves = leaves.into_iter().collect();
        (self.from, self.to) = (self.leaves.first().copied(), self.leaves.last().copied());
    }

    /// A press on one among `all` in their order: alone, in or out with ⌘, or all from the last one pressed with ⇧.
    fn press(&mut self, leaf: u32, all: &[u32], command: bool, shift: bool) {
        let place = |of: u32| all.iter().position(|l| *l == of);
        if let (true, Some(a), Some(b)) = (shift, self.from.and_then(place), place(leaf)) {
            if !command {
                self.leaves.clear();
            }
            self.leaves.extend(&all[a.min(b)..=a.max(b)]);
            self.to = Some(leaf);
            return;
        }
        if command {
            if !self.leaves.remove(&leaf) {
                self.leaves.insert(leaf);
            }
        } else {
            self.leaves = BTreeSet::from([leaf]);
        }
        (self.from, self.to) = (Some(leaf), Some(leaf));
    }
}

/// Pages in the order they stand, carried to stand before `to`.
pub(super) fn carried<T: Clone>(all: &[T], goes: impl Fn(&T) -> bool, to: usize) -> Vec<T> {
    let to = to.min(all.len());
    let stay = |part: &[T]| part.iter().filter(|l| !goes(l)).cloned().collect::<Vec<_>>();
    [stay(&all[..to]), all.iter().filter(|l| goes(l)).cloned().collect(), stay(&all[to..])].concat()
}

/// Pages as they are typed, `1-3, 7`.
pub(super) fn as_typed(pages: &[usize]) -> String {
    pages.chunk_by(|a, b| a + 1 == *b).map(|run| if run.len() == 1 { (run[0] + 1).to_string() } else { format!("{}-{}", run[0] + 1, run[run.len() - 1] + 1) }).collect::<Vec<_>>().join(", ")
}

const MINE: &str = "pdf-pages";

thread_local! {
    /// The pages last copied: the file they are of, how they were then, and which copy it was.
    static COPIED: RefCell<(u64, Option<(Arc<Base>, Edits)>)> = const { RefCell::new((0, None)) };
}

/// The pages on the clipboard, where the last thing copied was some here.
pub(super) fn copied(cx: &App) -> Option<(Arc<Base>, Edits)> {
    let said = cx.read_from_clipboard()?.metadata()?.strip_prefix(MINE)?.to_string();
    COPIED.with(|c| {
        let c = c.borrow();
        c.1.clone().filter(|_| said == format!(":{}:{}", std::process::id(), c.0))
    })
}

/// A file made a base of its own, of these pages alone.
fn few(base: &Base, edits: &Edits) -> Option<Base> {
    let bytes = base.apart(edits, &super::marks::System, None).ok()?;
    let read = || Base::read(Arc::new(hayro::hayro_syntax::Pdf::new(bytes).ok()?), "").ok();
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).ok().flatten()
}

/// The file `base` is closed: of what was copied out of it the pages alone are kept, or one copied page held all of it for as long as the app runs.
pub(super) fn closed(base: &Arc<Base>, cx: &mut App) {
    let held = COPIED.with(|c| {
        let c = c.borrow();
        c.1.clone().filter(|(of, _)| Arc::ptr_eq(of, base)).map(|(of, edits)| (c.0, of, edits))
    });
    let Some((n, of, edits)) = held else { return };
    cx.spawn(async move |cx| {
        let made = cx.background_executor().spawn(async move { few(&of, &edits) }).await;
        COPIED.with(|c| {
            let mut c = c.borrow_mut();
            // Another copy may have been made meanwhile.
            if let Some(made) = made.filter(|_| c.0 == n) {
                let edits = Edits::none(made.len());
                c.1 = Some((Arc::new(made), edits));
            }
        });
    })
    .detach();
}

impl Reader {
    /// The pages chosen, by where they stand, first to last.
    pub(super) fn picked_places(&self) -> Vec<usize> {
        let Some(doc) = self.doc() else { return Vec::new() };
        doc.leaves.iter().enumerate().filter(|(_, l)| self.picked.has(l.0)).map(|(n, _)| n).collect()
    }

    /// What is typed for the pages chosen where pages are asked for (`export.rs`): nothing with one or none, which is a page looked at.
    pub(crate) fn picked_typed(&self) -> String {
        let all = self.picked_places();
        if all.len() > 1 { as_typed(&all) } else { String::new() }
    }

    /// The pages a command on one is for: all that are chosen where it is one of them, else itself.
    pub(super) fn acted(&self, leaf: u32) -> Vec<u32> {
        let Some(doc) = self.doc() else { return Vec::new() };
        if !self.picked.has(leaf) {
            return vec![leaf];
        }
        doc.leaves.iter().map(|l| l.0).filter(|l| self.picked.has(*l)).collect()
    }

    /// A page pressed among the small ones. Whether it is one alone, which is gone to.
    pub(super) fn pick(&mut self, page: usize, held: Modifiers, cx: &mut Context<Self>) -> bool {
        let Some(doc) = self.doc().cloned() else { return false };
        let Some(leaf) = doc.leaves.get(page).map(|l| l.0) else { return false };
        let all: Vec<u32> = doc.leaves.iter().map(|l| l.0).collect();
        // With none chosen yet a run goes from the page read now.
        if self.picked.from.is_none() && held.shift {
            self.picked.from = all.get(self.page_now()).copied();
        }
        self.picked.press(leaf, &all, held.secondary(cx), held.shift);
        cx.notify();
        !held.secondary(cx) && !held.shift
    }

    /// Those a dragged box is over, with those that were chosen before it where it adds to them.
    pub(super) fn pick_boxed(&mut self, pages: &[usize], had: &[u32], cx: &mut Context<Self>) {
        let Some(doc) = self.doc().cloned() else { return };
        self.picked.only(pages.iter().filter_map(|p| doc.leaves.get(*p)).map(|l| l.0).chain(had.iter().copied()));
        cx.notify();
    }

    pub(super) fn pick_all(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc().cloned() else { return };
        self.picked.only(doc.leaves.iter().map(|l| l.0));
        // A run after it goes from the first.
        self.picked.from = doc.leaves.first().map(|l| l.0);
        cx.notify();
    }

    /// The one last chosen, by where it stands.
    pub(super) fn picked_at(&self) -> Option<usize> {
        self.doc()?.place_of(self.picked.to?)
    }

    pub(super) fn picked_leaves(&self) -> Vec<u32> {
        self.picked.leaves.iter().copied().collect()
    }

    /// The arrows on the contact sheet: the page so far on chosen, or with ⇧ all to it.
    pub(super) fn pick_step(&mut self, by: isize, shift: bool, cx: &mut Context<Self>) -> Option<usize> {
        let doc = self.doc().cloned()?;
        let to = match self.picked_at() {
            Some(at) => at.checked_add_signed(by).filter(|to| *to < doc.len())?,
            None => self.page_now(),
        };
        self.pick(to, Modifiers { shift, ..Default::default() }, cx);
        Some(to)
    }

    /// The keys that are the chosen pages' business: while the contact sheet shows, or once some were chosen beside the pages. Whether it was one.
    pub(super) fn picked_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.framed || self.unmarked {
            return false;
        }
        let m = &e.keystroke.modifiers;
        let cmd = m.secondary(cx) && !m.alt && !m.shift;
        let key = e.keystroke.key.as_str();
        if self.contact.on && self.contact_key(e, window, cx) {
            return true;
        }
        if key == "v" && cmd && copied(cx).is_some() {
            self.paste_pages(None, cx);
            return true;
        }
        if self.picked.is_empty() {
            return false;
        }
        let Some(leaf) = self.picked.leaves.first().copied() else { return false };
        match key {
            "a" if cmd => self.pick_all(cx),
            "c" if cmd => drop(self.copy_pages(leaf, cx)),
            "x" if cmd => {
                if self.copy_pages(leaf, cx) {
                    self.cut_pages(leaf, cx);
                }
            }
            "backspace" | "delete" if !m.modified() || cmd => self.cut_pages(leaf, cx),
            _ => return false,
        }
        true
    }

    // -- the clipboard --------------------------------------------------------------

    /// The pages copied, for this file or another. Whether they were.
    pub(super) fn copy_pages(&mut self, leaf: u32, cx: &mut Context<Self>) -> bool {
        if self.forbidden(super::owner::Forbid::Copy, cx) {
            return false;
        }
        let Some((_, base)) = self.marking.base.clone() else { return false };
        let edits = self.edits_of(&self.acted(leaf));
        let n = COPIED.with(|c| {
            let mut c = c.borrow_mut();
            c.0 += 1;
            c.1 = Some((base, edits));
            c.0
        });
        let words = self.doc().cloned().map(|doc| self.acted(leaf).iter().take(20).filter_map(|l| doc.words_now(doc.place_of(*l)?)).map(|w| w.text(0..w.len())).collect::<Vec<_>>().join("\n")).unwrap_or_default();
        cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(words, format!("{MINE}:{}:{n}", std::process::id())));
        true
    }

    /// The pages on the clipboard put after one, or after those chosen, else after the page read now: made a file of their own first, so what was done to them and not saved comes along.
    pub(super) fn paste_pages(&mut self, after: Option<u32>, cx: &mut Context<Self>) {
        let Some((base, edits)) = copied(cx) else { return };
        if self.refuse_pages(cx) {
            return;
        }
        let Some(doc) = self.doc().cloned() else { return };
        let after = after.or_else(|| self.picked_places().last().and_then(|p| doc.leaves.get(*p)).map(|l| l.0)).or_else(|| doc.leaves.get(self.page_now()).map(|l| l.0));
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_executor()
                .spawn(async move { few(&base, &edits) })
                .await;
            let _ = this.update(cx, |this, cx| match made {
                Some(base) => this.put_pages(Arc::new(base), after, cx),
                None => cx.emit(ReaderEvent::Bad(t("That could not be done to this PDF.").into())),
            });
        })
        .detach();
    }

    /// All the pages of another file put after one, and chosen.
    pub(super) fn put_pages(&mut self, base: Arc<Base>, after: Option<u32>, cx: &mut Context<Self>) {
        let new: Vec<pdf::Leaf> = (0..base.len()).map(|n| pdf::Leaf::new(self.marking.leaf_name(), pdf::From::Other(base.clone(), n))).collect();
        self.land = new.first().map(|l| l.key);
        self.contact.due = self.land;
        let keys: Vec<u32> = new.iter().map(|l| l.key).collect();
        self.change_leaves(|all| {
            let at = after.and_then(|after| all.iter().position(|l| l.key == after)).map_or(all.len(), |at| at + 1);
            all.splice(at..at, new);
        }, cx);
        self.picked.only(keys);
    }

    /// What was done to the file, of these pages alone.
    pub(super) fn edits_of(&self, leaves: &[u32]) -> Edits {
        let leaves: HashSet<u32> = leaves.iter().copied().collect();
        let mut edits = self.marking.now.clone();
        Arc::make_mut(&mut edits.leaves).retain(|l| leaves.contains(&l.key));
        edits
    }

    /// Pages taken out, the one after them read where one of them was. One always stays.
    pub(super) fn cut_pages(&mut self, leaf: u32, cx: &mut Context<Self>) {
        let gone: HashSet<u32> = self.acted(leaf).into_iter().collect();
        let now = self.marking.now.leaves.clone();
        if gone.len() >= now.len() {
            return cx.emit(ReaderEvent::Bad(t("A PDF has at least one page.").into()));
        }
        let read = self.doc().and_then(|d| d.leaves.get(self.page_now())).map(|l| l.0);
        if read.is_some_and(|r| gone.contains(&r)) {
            let last = now.iter().rposition(|l| gone.contains(&l.key)).unwrap_or(0);
            self.land = now[last..].iter().find(|l| !gone.contains(&l.key)).or_else(|| now[..last].iter().rev().find(|l| !gone.contains(&l.key))).map(|l| l.key);
        }
        self.change_leaves(|all| all.retain(|l| !gone.contains(&l.key)), cx);
        self.picked.clear();
    }

    // -- out of the file ----------------------------------------------------------------

    /// The pages as they are now, a file of their own with nothing of the others in it.
    pub(super) fn pages_out(&mut self, leaf: u32, cx: &mut Context<Self>) {
        if self.forbidden(super::owner::Forbid::Copy, cx) {
            return;
        }
        let (Some((_, base)), Some(doc)) = (self.marking.base.clone(), self.doc().cloned()) else { return };
        let leaves = self.acted(leaf);
        let places: Vec<usize> = leaves.iter().filter_map(|l| doc.place_of(*l)).collect();
        let edits = self.edits_of(&leaves);
        let stem = self.path.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let title = if leaves.len() > 1 { t("Save Pages As…") } else { t("Save This Page As…") };
        let asked = crate::ask::place("pdf-page-out", title, format!("{stem} {}.pdf", as_typed(&places)), self.path.parent().map(Path::to_path_buf), cx);
        cx.spawn(async move |this, cx| {
            let Some(mut to) = asked.await else { return };
            if to.extension().is_none() {
                to.set_extension("pdf");
            }
            let done = cx
                .background_executor()
                .spawn(async move {
                    let bytes = base.alone(&edits, &super::marks::System).map_err(|_| t("That could not be done to this PDF.").to_string())?;
                    crate::deck::put_file(&to, &bytes).map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |_, cx| {
                if let Err(why) = done {
                    cx.emit(ReaderEvent::Bad(why));
                }
            });
        })
        .detach();
    }

    /// The pages through the system's printing.
    pub(super) fn print_pages(&mut self, leaf: u32, window: &mut Window, cx: &mut Context<Self>) {
        if self.forbidden(super::owner::Forbid::Print, cx) {
            return;
        }
        let Some((_, base)) = self.marking.base.clone() else { return };
        let edits = self.edits_of(&self.acted(leaf));
        let title = self.path.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        cx.spawn_in(window, async move |this, cx| {
            let made = cx.background_executor().spawn(async move { base.apart(&edits, &super::marks::System, None).ok() }).await;
            let _ = this.update_in(cx, |_, window, cx| {
                if !made.is_some_and(|bytes| crate::sys::print_pdf(window, &bytes, &title, None)) {
                    cx.emit(ReaderEvent::Bad(t("This file could not be printed.").into()));
                }
            });
        })
        .detach();
    }

    /// A press on what lists pages has the keyboard come to it.
    pub(super) fn pages_pressed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        swallow_click(window, cx);
        self.put_down(window, cx);
        window.focus(&self.focus, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{as_typed, carried, Picked};

    #[test]
    fn presses_choose_as_they_do_in_any_list() {
        let all = [10, 11, 12, 13, 14];
        let of = |p: &Picked| p.leaves.iter().copied().collect::<Vec<_>>();
        let mut p = Picked::default();
        p.press(11, &all, false, false);
        p.press(13, &all, false, true);
        assert_eq!(of(&p), [11, 12, 13]);
        // From the same one, the other way.
        p.press(10, &all, false, true);
        assert_eq!(of(&p), [10, 11]);
        p.press(14, &all, true, false);
        p.press(10, &all, true, false);
        assert_eq!(of(&p), [11, 14]);
        p.press(12, &all, false, false);
        assert_eq!(of(&p), [12]);
        assert!(p.clear() && !p.clear());
    }

    #[test]
    fn pages_carried_stand_together_where_they_are_let_go() {
        let to = |goes: &[u32], to| carried(&[0, 1, 2, 3, 4], |l| goes.contains(l), to);
        assert_eq!(to(&[1, 3], 0), [1, 3, 0, 2, 4]);
        assert_eq!(to(&[1, 3], 5), [0, 2, 4, 1, 3]);
        assert_eq!(to(&[0, 1], 3), [2, 0, 1, 3, 4]);
        assert_eq!(to(&[2], 2), [0, 1, 2, 3, 4]);
        assert_eq!(to(&[2], 3), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn pages_are_named_as_they_would_be_typed() {
        assert_eq!(as_typed(&[0, 1, 2, 6]), "1-3, 7");
        assert_eq!(as_typed(&[4]), "5");
    }
}
