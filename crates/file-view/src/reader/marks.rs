//! What is done to a PDF as it is read: marks put on its pages, its form filled in, its pages moved. All of it is kept apart from the file as `Edits` (`file_core::pdf_marks`), one step back is the `Edits` before, and what shows is the file with them written after it, read again by the engine that drew it: what is seen is what is saved. `docs/pdf.md`, Marks.

use std::collections::BTreeSet;

use file_core::pdf_marks::{self as pdf, Base, Edits, FaceFile, Faces, Field, How, Kind, Mark, May, Why};

use super::hand::{Grip, Hand};
use super::*;

/// How many steps back are kept.
const STEPS: usize = 500;

/// A mark by its page's leaf and its own name.
pub(super) type Named = (u32, u64);

/// The faces behind the ones every reader has.
pub(super) struct System;

impl Faces for System {
    fn holding(&self, c: char, bold: bool) -> Option<FaceFile> {
        faces::holding(c, bold)
    }
}

struct Step {
    edits: Edits,
    chosen: Option<Named>,
    /// What was being done: the next change of the same is part of this step.
    same: Option<u64>,
}

/// What is being typed, on a page or in a field of its form.
pub(super) enum What {
    Mark(Named),
    Field(u32, usize),
}

pub(super) struct Writing {
    pub(super) what: What,
    pub(super) lines: bool,
    /// Its step back, one for all that is typed.
    pub(super) step: u64,
    /// The width was set by hand, and the words keep to it.
    pub(super) wide: bool,
}

/// The card with a mark's words.
pub(super) struct Card {
    pub(super) of: Named,
    pub(super) born: Instant,
    pub(super) step: u64,
}

pub(super) struct Marking {
    /// The file as it was opened, and what writing to it needs.
    pub(super) base: Option<(Arc<Doc>, Arc<Base>)>,
    /// Why nothing can be done to it.
    pub(super) shut: Option<Why>,
    pub(super) now: Edits,
    saved: Edits,
    /// What the pages that show have of it, with what was in the hand and dressed then.
    seen: (Edits, Option<Named>, BTreeSet<u32>),
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// Each page's own marks and fields, as they are read.
    held: HashMap<u32, Arc<Vec<Mark>>>,
    pub(super) fields: HashMap<u32, Arc<Vec<Field>>>,
    asked: HashSet<u32>,
    /// Pages with a mark that the file does not say how to draw.
    dress: BTreeSet<u32>,
    pub(super) chosen: Option<Named>,
    pub(super) hand: Option<Hand>,
    /// The tools for marking are out.
    pub(super) out: bool,
    pub(super) grip: Option<Grip>,
    /// A mark in the hand, left out of its page meanwhile.
    pub(super) lifted: Option<Named>,
    /// Marks drawn over their pages until those have them.
    pub(super) over: Vec<(u32, Mark)>,
    /// The pages that will have them.
    over_in: u64,
    pub(super) pictures: HashMap<Named, (Arc<RenderImage>, u32)>,
    busy: bool,
    again: bool,
    pub(super) card: Option<Card>,
    /// The part of a page chosen, by its leaf and in its units.
    pub(super) area: Option<(u32, [f64; 4])>,
    pub(super) writing: Option<Writing>,
    next: u64,
    /// What is here came from a draft, and is still to be saved.
    restored: bool,
    /// The file as it was last written here: when, and how long.
    pub(super) wrote: Option<(std::time::SystemTime, u64)>,
    /// It was written anew whole, so what is on the disk does not begin with what was opened.
    whole_on_disk: bool,
    drafted: RefCell<Option<(Edits, Arc<crate::pane::Office>)>>,
}

impl Default for Marking {
    fn default() -> Self {
        let none = Edits::none(0);
        Marking {
            base: None,
            shut: None,
            now: none.clone(),
            saved: none.clone(),
            seen: (none, None, BTreeSet::new()),
            undo: Vec::new(),
            redo: Vec::new(),
            held: HashMap::new(),
            fields: HashMap::new(),
            asked: HashSet::new(),
            dress: BTreeSet::new(),
            chosen: None,
            hand: None,
            out: false,
            grip: None,
            lifted: None,
            over: Vec::new(),
            over_in: 0,
            pictures: HashMap::new(),
            busy: false,
            again: false,
            card: None,
            area: None,
            writing: None,
            next: 1 << 32,
            restored: false,
            wrote: None,
            whole_on_disk: false,
            drafted: RefCell::new(None),
        }
    }
}

impl Marking {
    /// A name nothing has yet, for a mark, a leaf or a step.
    pub(super) fn name(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// The same for a page put in: past the numbers of any file's own.
    pub(super) fn leaf_name(&mut self) -> u32 {
        self.name() as u32 | 1 << 31
    }

    /// The marks of a page as they are in `edits`.
    fn of(&self, edits: &Edits, leaf: u32) -> Arc<Vec<Mark>> {
        edits.leaves.iter().find(|l| l.key == leaf).and_then(|l| l.marks.clone()).or_else(|| self.held.get(&leaf).cloned()).unwrap_or_default()
    }

    pub(super) fn marks(&self, leaf: u32) -> Arc<Vec<Mark>> {
        self.of(&self.now, leaf)
    }

    pub(super) fn mark(&self, (leaf, id): Named) -> Option<Mark> {
        self.marks(leaf).iter().find(|m| m.id == id).cloned()
    }

    pub(super) fn may(&self) -> May {
        self.base.as_ref().map_or(May { mark: false, fill: false, pages: false, print: true, copy: true }, |(_, b)| b.may())
    }

    fn dirty(&self) -> bool {
        self.restored || self.now != self.saved
    }

    /// Whether a page looks in one of two states as it does in the other: `was` is what it is in the first, found by who asks it of all of them.
    fn alike(&self, (a, a_lift, a_dress): &(Edits, Option<Named>, BTreeSet<u32>), (b, b_lift, b_dress): &(Edits, Option<Named>, BTreeSet<u32>), was: Option<&pdf::Leaf>, now: &pdf::Leaf) -> bool {
        let leaf = now.key;
        let of = |l: &pdf::Leaf| (l.from.clone(), l.turn, l.crop);
        let lift = |l: &Option<Named>| l.filter(|l| l.0 == leaf);
        if was.map(of) != Some(of(now)) || lift(a_lift) != lift(b_lift) || a_dress.contains(&leaf) != b_dress.contains(&leaf) {
            return false;
        }
        if !Arc::ptr_eq(&a.fields, &b.fields) {
            let other = |f: &Field| a.fields.get(&f.of) != b.fields.get(&f.of);
            // A page not read yet may have a box of a field that changed.
            if self.fields.get(&leaf).is_none_or(|all| all.iter().any(other)) {
                return false;
            }
        }
        let marks = |l: Option<&pdf::Leaf>| l.and_then(|l| l.marks.clone()).or_else(|| self.held.get(&leaf).cloned()).unwrap_or_default();
        let (a, b) = (marks(was), marks(Some(now)));
        Arc::ptr_eq(&a, &b) || a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| a.id == b.id && a.looks(b))
    }
}

/// A file's time and length, by which one written since is told.
fn stamp(path: &Path) -> Option<(std::time::SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

impl Reader {
    // -- the file ---------------------------------------------------------------

    /// The file opened: what writing to it needs is read while its pages show.
    pub(super) fn marks_opened(&mut self, doc: &Arc<Doc>, cx: &mut Context<Self>) {
        let out = self.marking.out;
        let none = Edits::none(doc.len());
        self.marking = Marking { out, now: none.clone(), saved: none.clone(), seen: (none, None, BTreeSet::new()), next: self.marking.next, restored: std::mem::take(&mut self.restores), ..Default::default() };
        self.marking.wrote = stamp(&self.path);
        if self.marking.restored {
            // The file may have changed since what is here was typed over it.
            self.marking.wrote = self.marking.wrote.filter(|w| Some(w.0) == self.draft_of).or(self.draft_of.map(|at| (at, 0)));
            self.draft_at = None;
        }
        self.list = Default::default();
        let (doc, serial) = (doc.clone(), self.opening);
        cx.spawn(async move |this, cx| {
            let of = doc.clone();
            let read = cx.background_executor().spawn(async move { std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Base::read(of.pdf.clone(), &of.given))).unwrap_or(Err(Why::Broken)) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.opening != serial {
                    return;
                }
                match read {
                    Ok(base) => this.marking.base = Some((doc, Arc::new(base))),
                    Err(why) => this.marking.shut = Some(why),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The marks and the fields of the pages in view, read once for each.
    pub(super) fn marks_read(&mut self, pages: impl Iterator<Item = usize>, cx: &mut Context<Self>) {
        let (Some(doc), Some((_, base))) = (self.doc().cloned(), self.marking.base.clone()) else { return };
        let mut due = Vec::new();
        for page in pages {
            let Some((leaf, _)) = doc.leaves.get(page).copied() else { continue };
            if !self.marking.asked.insert(leaf) {
                continue;
            }
            let from = self.marking.now.leaves.iter().find(|l| l.key == leaf).map(|l| l.from.clone());
            due.push((leaf, from));
        }
        if due.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    let one = |(leaf, from): (u32, Option<pdf::From>)| {
                        let (marks, fields, bare) = match from {
                            Some(pdf::From::Page(n)) => {
                                let marks = base.marks(n);
                                let bare = base.undrawn(&marks);
                                (marks, base.fields(n), bare)
                            }
                            // What was drawn over took the fields under it along.
                            Some(pdf::From::Redrawn(_, n, over)) => {
                                let marks = base.marks(n);
                                let bare = base.undrawn(&marks);
                                let mut fields = base.fields(n);
                                fields.retain(|f| !super::area::under(f.rect, &over));
                                (marks, fields, bare)
                            }
                            // Another file's fields are not this form's.
                            Some(pdf::From::Other(other, n)) => {
                                let marks = other.marks(n);
                                let bare = other.undrawn(&marks);
                                (marks, Vec::new(), bare)
                            }
                            _ => Default::default(),
                        };
                        (leaf, Arc::new(marks), Arc::new(fields), bare)
                    };
                    due.into_iter().map(one).collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let mut bare = false;
                for (leaf, marks, fields, undrawn) in read {
                    this.marking.held.insert(leaf, marks);
                    this.marking.fields.insert(leaf, fields);
                    if undrawn {
                        bare |= this.marking.dress.insert(leaf);
                    }
                }
                if bare {
                    this.show_anew(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    // -- changing it --------------------------------------------------------------

    /// A change made: one step back, or part of the last where both are of `same`.
    pub(super) fn change(&mut self, same: Option<u64>, make: impl FnOnce(&mut Edits), cx: &mut Context<Self>) {
        let m = &mut self.marking;
        let was = m.now.clone();
        make(&mut m.now);
        if m.now == was {
            return;
        }
        let goes_on = same.is_some() && m.undo.last().is_some_and(|s| s.same == same);
        if !goes_on {
            m.undo.push(Step { edits: was, chosen: m.chosen, same });
            if m.undo.len() > STEPS {
                m.undo.remove(0);
            }
        }
        // What came back to where it began was no step.
        if goes_on && m.undo.last().is_some_and(|s| s.edits == m.now) {
            m.undo.pop();
        }
        m.redo.clear();
        self.list.stale = true;
        cx.emit(ReaderEvent::Changed);
        self.show_anew(cx);
        cx.notify();
    }

    /// A page's marks changed.
    pub(super) fn change_marks(&mut self, leaf: u32, same: Option<u64>, make: impl FnOnce(&mut Vec<Mark>), cx: &mut Context<Self>) {
        let mut marks = self.marking.marks(leaf).to_vec();
        make(&mut marks);
        // As the file has them, they are the file's.
        let own = self.marking.held.get(&leaf).is_some_and(|held| held.len() == marks.len() && held.iter().zip(&marks).all(|(a, b)| a.id == b.id && a.same(b)));
        self.change(same, |edits| {
            let Some(at) = edits.leaves.iter().position(|l| l.key == leaf) else { return };
            if edits.leaves[at].marks.as_deref().is_some_and(|m| *m == marks) || own && edits.leaves[at].marks.is_none() {
                return;
            }
            Arc::make_mut(&mut edits.leaves)[at].marks = (!own).then(|| Arc::new(marks));
        }, cx);
    }

    /// One mark changed, and dated.
    pub(super) fn change_mark(&mut self, (leaf, id): Named, same: Option<u64>, make: impl FnOnce(&mut Mark), cx: &mut Context<Self>) {
        self.change_marks(leaf, same, |all| {
            if let Some(m) = all.iter_mut().find(|m| m.id == id && !m.held) {
                let was = m.clone();
                make(m);
                if *m != was {
                    m.when = pdf::now();
                }
            }
        }, cx);
    }

    pub(crate) fn step_back(&mut self, again: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.put_down(window, cx);
        let m = &mut self.marking;
        let (from, to) = if again { (&mut m.redo, &mut m.undo) } else { (&mut m.undo, &mut m.redo) };
        let Some(step) = from.pop() else { return };
        let was = std::mem::replace(&mut m.now, step.edits);
        to.push(Step { edits: was.clone(), chosen: m.chosen, same: None });
        m.chosen = step.chosen.filter(|c| m.mark(*c).is_some());
        // Where it was done comes into sight.
        let now = &self.marking.now;
        let other = now.leaves.iter().enumerate().position(|(n, l)| was.leaves.get(n).is_none_or(|w| w != l));
        let mark = other.and_then(|n| {
            let (a, b) = (self.marking.of(now, now.leaves[n].key), self.marking.of(&was, now.leaves[n].key));
            a.iter().chain(b.iter()).find(|m| !a.contains(m) || !b.contains(m)).cloned()
        });
        self.list.stale = true;
        cx.emit(ReaderEvent::Changed);
        self.show_anew(cx);
        if let Some(page) = other.filter(|n| *n < self.layout.len()) {
            match mark {
                // In sight, the view has no reason to move.
                Some(mark) if !self.mark_seen(page, &mark) => self.go_mark(page, &mark, false, cx),
                Some(_) => {}
                None => self.go_seen(page, cx),
            }
        }
        cx.notify();
    }

    pub(crate) fn can_step(&self) -> (bool, bool) {
        (!self.marking.undo.is_empty(), !self.marking.redo.is_empty())
    }

    /// A page brought into sight where none of it is.
    fn go_seen(&mut self, page: usize, cx: &mut Context<Self>) {
        let y = self.heading_for();
        if !self.layout.between(y, y + self.view_room().1 as f64).contains(&page) {
            self.go((page, None), false, cx);
        }
    }

    fn mark_seen(&self, page: usize, mark: &Mark) -> bool {
        self.box_in(page, mark.rect).is_some_and(|b| crate::sight::seen(b[1] as f64, b[3] as f64, 0., self.view_room().1 as f64))
    }

    /// A mark brought into sight, by the rule every jump goes by.
    pub(super) fn go_mark(&mut self, page: usize, mark: &Mark, far: bool, cx: &mut Context<Self>) {
        let Some(b) = self.box_on(page, mark.rect) else { return };
        let [_, top, ..] = self.layout.page(page);
        if let Some(to) = self.jump_for(top + b[1] as f64, top + b[3] as f64) {
            if far {
                self.leave();
            }
            self.glide_to(to, cx);
        }
        cx.notify();
    }

    // -- showing it -----------------------------------------------------------------

    /// The pages drawn anew with what was changed: the file and the changes after it read as one, off the main thread, the pages that look the same keeping what is drawn of them. One at a time, the last asked for always made.
    pub(super) fn show_anew(&mut self, cx: &mut Context<Self>) {
        let (Some(doc), Some((own, base))) = (self.doc().cloned(), self.marking.base.clone()) else { return };
        if self.marking.busy {
            self.marking.again = true;
            return;
        }
        let m = &self.marking;
        let to = (m.now.clone(), m.lifted, m.dress.clone());
        // Each found once for all: a file may have ten thousand.
        let seen: HashMap<u32, &pdf::Leaf> = m.seen.0.leaves.iter().map(|l| (l.key, l)).collect();
        let kept: Vec<file::Kept> = to.0.leaves.iter().map(|l| (l.key, doc.place_of(l.key).is_some() && m.alike(&m.seen, &to, seen.get(&l.key).copied(), l))).collect();
        let moved = kept.len() != doc.len() || kept.iter().zip(&doc.leaves).any(|(a, b)| a.0 != b.0);
        if !moved && kept.iter().all(|k| k.1) {
            self.marking.seen = to;
            self.clear_over();
            return;
        }
        self.marking.busy = true;
        let serial = self.opening;
        cx.spawn(async move |this, cx| {
            let (edits, hide, dress) = to.clone();
            let made = cx
                .background_executor()
                .spawn(async move {
                    // Taken back to nothing, it is the file itself.
                    if hide.is_none() && dress.is_empty() && edits == Edits::none(base.len()) {
                        return Some(own);
                    }
                    doc.changed(&own, &kept, |after| base.tail(&edits, &System, &How { dress: dress.clone(), hide, after, ..Default::default() }).ok()).map(Arc::new)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.opening != serial {
                    return;
                }
                this.marking.busy = false;
                match made {
                    Some(doc) => this.changed_shown(doc, to, moved, cx),
                    // Nothing that cannot be shown is kept, or it would be saved unseen.
                    None => {
                        cx.emit(ReaderEvent::Bad(t("That could not be done to this PDF.").into()));
                        if let Some(step) = this.marking.undo.pop() {
                            this.marking.now = step.edits;
                        }
                        (this.marking.lifted, this.marking.over) = (None, Vec::new());
                    }
                }
                if std::mem::take(&mut this.marking.again) {
                    this.show_anew(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn changed_shown(&mut self, doc: Arc<Doc>, to: (Edits, Option<Named>, BTreeSet<u32>), moved: bool, cx: &mut Context<Self>) {
        let was = self.doc().cloned();
        for (n, (leaf, drawn)) in doc.leaves.iter().enumerate() {
            let before = was.as_ref().and_then(|w| Some(w.leaves[w.place_of(*leaf)?].1));
            if let Some(before) = before.filter(|b| b != drawn) {
                self.before.entry(*leaf).or_insert(before);
                self.links.remove(&n);
                self.took.remove(&n);
            }
        }
        if moved {
            (self.links, self.took, self.sel, self.drag, self.went) = (HashMap::new(), HashMap::new(), None, None, None);
            // What was read stays where it was, wherever that page is now.
            if let Some((leaf, down)) = was.as_ref().filter(|w| w.len() > 0).map(|w| (w.leaves[self.standing().0.min(w.len() - 1)].0, self.standing().1)) {
                let page = doc.place_of(leaf).unwrap_or_else(|| self.standing().0.min(doc.len() - 1));
                self.due = Some((self.land.take().and_then(|leaf| doc.place_of(leaf)).unwrap_or(page), down));
            }
            self.back.retain(|(page, _)| *page < doc.len());
            self.forward.retain(|(page, _)| *page < doc.len());
        }
        // A page drawn over, or taken back to what it was, has other fields.
        let seen: HashMap<u32, &pdf::Leaf> = self.marking.seen.0.leaves.iter().map(|l| (l.key, l)).collect();
        for leaf in to.0.leaves.iter() {
            if seen.get(&leaf.key).is_some_and(|l| l.from != leaf.from) {
                self.marking.asked.remove(&leaf.key);
            }
        }
        self.marking.area = self.marking.area.filter(|(leaf, _)| doc.place_of(*leaf).is_some());
        self.asked.clear();
        self.marking.seen = to;
        self.marking.over_in = doc.id;
        self.stage = Stage::Open(doc.clone());
        if moved {
            self.find_again(cx);
            cx.spawn(async move |this, cx| {
                let of = doc.clone();
                cx.background_executor().spawn(async move { of.headings().len() }).await;
                let _ = this.update(cx, |this, cx| {
                    this.side_read(&doc);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// The pages in view are drawn as they are: what stood over them until then goes.
    pub(super) fn marks_drawn(&mut self) {
        if !self.marking.over.is_empty() && self.doc().is_some_and(|d| d.id == self.marking.over_in) && !self.marking.busy {
            self.clear_over();
        }
    }

    /// All but what is still in the hand, or being written.
    fn clear_over(&mut self) {
        let held = match &self.marking.grip {
            Some(Grip::Draw(_, _, mark)) => Some(mark.id),
            _ => self.marking.lifted.map(|l| l.1),
        };
        self.marking.over.retain(|(_, m)| Some(m.id) == held);
    }

    // -- saving it ----------------------------------------------------------------------

    pub(crate) fn dirty(&self) -> bool {
        self.restores || self.marking.dirty()
    }

    /// Whether what it was opened from, a draft, is not read yet.
    pub(crate) fn restoring(&self) -> bool {
        self.restores || self.marking.restored && self.marking.base.is_none()
    }

    /// Whether the file on the disk is the one known here.
    pub(crate) fn stands(&self) -> bool {
        let now = stamp(&self.path);
        now.is_none() || now == self.marking.wrote
    }

    pub(crate) fn mtime(&self) -> Option<std::time::SystemTime> {
        self.marking.wrote.map(|w| w.0)
    }

    /// The whole file as it is now.
    fn bytes(edits: &Edits, base: &Base) -> Result<Vec<u8>, Why> {
        if base.anew(edits) {
            return base.whole(edits, &System);
        }
        let mut out = base.bytes().to_vec();
        if *edits != Edits::none(base.len()) {
            out.extend(base.tail(edits, &System, &How::default())?);
        }
        Ok(out)
    }

    /// Written to its file. What the file had when it was opened is not touched, only what comes after it, where that can be: a program that ends in the middle of it leaves the file it was.
    pub(crate) fn save(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let to = self.path.clone();
        self.write(&to, cx)
    }

    /// Written to another path, which is its file from now on.
    pub(crate) fn save_as(&mut self, to: &Path, cx: &mut Context<Self>) -> Result<(), String> {
        self.write(to, cx)?;
        self.path = to.to_path_buf();
        self.marking.wrote = stamp(to);
        self.mtime = self.mtime();
        Ok(())
    }

    fn write(&mut self, to: &Path, cx: &mut Context<Self>) -> Result<(), String> {
        let Some((_, base)) = self.marking.base.clone() else { return Err(t("This PDF cannot be written.").into()) };
        let edits = self.marking.now.clone();
        let failed = |_: Why| t("This PDF cannot be written.").to_string();
        let own = base.bytes().len() as u64;
        let ours = to == self.path && !self.marking.restored && !base.anew(&edits) && self.marking.wrote.is_some_and(|w| stamp(to) == Some(w) && w.1 >= own) && !self.marking.whole_on_disk;
        if ours {
            let tail = if edits == Edits::none(base.len()) { Vec::new() } else { base.tail(&edits, &System, &How::default()).map_err(failed)? };
            let put = || {
                use std::io::{Seek as _, Write as _};
                let mut file = std::fs::File::options().write(true).open(to)?;
                file.set_len(own)?;
                file.seek(std::io::SeekFrom::End(0))?;
                file.write_all(&tail)?;
                file.sync_all()
            };
            put().map_err(|e: std::io::Error| e.to_string())?;
        } else {
            let bytes = Self::bytes(&edits, &base).map_err(failed)?;
            crate::deck::put_file(to, &bytes).map_err(|e| e.to_string())?;
            // Written anew, its beginning is no longer the one held here.
            self.marking.whole_on_disk = base.anew(&edits);
        }
        self.marking.wrote = stamp(to);
        self.mtime = self.mtime();
        self.marking.saved = edits;
        self.marking.restored = false;
        // What is typed from here on is a step of its own.
        if let Some(step) = self.marking.undo.last_mut() {
            step.same = None;
        }
        cx.emit(ReaderEvent::Changed);
        cx.notify();
        Ok(())
    }

    /// What is here and not saved, as a file of its own.
    pub(crate) fn draft(&self) -> Option<Arc<crate::pane::Office>> {
        let (_, base) = self.marking.base.clone()?;
        let edits = &self.marking.now;
        let mut drafted = self.marking.drafted.borrow_mut();
        if let Some((_, kept)) = drafted.as_ref().filter(|(of, _)| of == edits) {
            return Some(kept.clone());
        }
        let of = edits.clone();
        let kept = crate::pane::Office::new("pdf", true, move || Self::bytes(&of, &base).map_err(|e| format!("{e:?}")));
        *drafted = Some((edits.clone(), kept.clone()));
        Some(kept)
    }

    /// Why nothing can be put on this file, said once it is asked for.
    pub(super) fn refused(&self) -> Option<String> {
        let m = &self.marking;
        // Its owner's word is asked for by a card where there is one (`owner.rs`).
        match (&m.shut, &m.base) {
            (Some(Why::Locked), _) => Some(t("The lock on this PDF lets nobody change it.").into()),
            (Some(Why::Broken), _) => Some(t("This PDF is damaged and cannot be written.").into()),
            (None, Some((_, base))) if !base.may().mark => Some(t("The owner of this PDF lets nobody change it.").into()),
            _ => None,
        }
    }

    /// A new mark put on a page, and chosen.
    pub(super) fn put_mark(&mut self, leaf: u32, mut mark: Mark, choose: bool, same: Option<u64>, cx: &mut Context<Self>) -> Named {
        mark.by = crate::host::given_name();
        mark.when = pdf::now();
        let named = (leaf, mark.id);
        if mark.kind != Kind::Text {
            self.marking.over.push((leaf, mark.clone()));
        }
        self.change_marks(leaf, same, |all| all.push(mark), cx);
        if choose {
            self.marking.chosen = Some(named);
        }
        named
    }

    /// The mark chosen taken out.
    pub(super) fn cut_mark(&mut self, named: Named, cx: &mut Context<Self>) {
        if self.marking.mark(named).is_none_or(|m| m.held) {
            return;
        }
        self.change_marks(named.0, None, |all| all.retain(|m| m.id != named.1), cx);
        self.marking.chosen = None;
        self.marking.card = None;
    }
}
