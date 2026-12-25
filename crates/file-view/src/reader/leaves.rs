//! A PDF's pages as things of their own, from the list beside them: turned, taken out, carried to another place, and others put in, bare or from another file.

use file_core::pdf_marks::{self as pdf, Base, Leaf};

use super::*;
use crate::panel::Carry;

impl Reader {
    /// The pages changed as a list: refused, and said, where the file is not to be.
    fn change_leaves(&mut self, make: impl FnOnce(&mut Vec<Leaf>), cx: &mut Context<Self>) {
        if self.refuse(cx) {
            return;
        }
        if !self.marking.may().pages {
            cx.emit(ReaderEvent::Bad(t("The owner of this PDF lets nobody change it.").into()));
            return;
        }
        self.marking.chosen = None;
        self.marking.card = None;
        self.change(None, |edits| make(Arc::make_mut(&mut edits.leaves)), cx);
    }

    /// What a right click on a small page offers.
    pub(super) fn leaf_menu(&mut self, page: usize, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(leaf) = self.doc().and_then(|d| d.leaves.get(page)).map(|l| l.0) else { return };
        let item = |name, what| (name, MenuDo::Read(what, false));
        let mut items = vec![
            item(t("Rotate Left"), ReadDo::PageTurn(leaf, 3)),
            item(t("Rotate Right"), ReadDo::PageTurn(leaf, 1)),
            ("", MenuDo::Rule),
            item(t("Insert Blank Page"), ReadDo::PageBlank(leaf)),
            item(t("Insert Pages from a PDF…"), ReadDo::PageFile(leaf)),
        ];
        if self.layout.len() > 1 {
            items.push(("", MenuDo::Rule));
            items.push(item(t("Delete Page"), ReadDo::PageGone(leaf)));
        }
        cx.emit(ReaderEvent::Menu(at, items));
    }

    pub(super) fn leaf_do(&mut self, what: ReadDo, cx: &mut Context<Self>) {
        let place = |all: &[Leaf], key: u32| all.iter().position(|l| l.key == key);
        match what {
            ReadDo::PageTurn(key, by) => self.change_leaves(|all| {
                if let Some(at) = place(all, key) {
                    all[at].turn = (all[at].turn + by) % 4;
                }
            }, cx),
            ReadDo::PageGone(key) => {
                // The page after it comes where it was.
                let now = &self.marking.now.leaves;
                self.land = place(now, key).and_then(|at| now.get(at + 1).or_else(|| now.get(at.checked_sub(1)?))).map(|l| l.key).filter(|_| self.doc().and_then(|d| d.place_of(key)) == Some(self.page_now()));
                self.change_leaves(|all| {
                    if all.len() > 1 {
                        all.retain(|l| l.key != key);
                    }
                }, cx);
            }
            ReadDo::PageBlank(key) => {
                // As large as the one it comes after, and standing as that does.
                let size = self.doc().and_then(|d| Some(d.sizes[d.place_of(key)?])).unwrap_or((612., 792.));
                let new = self.marking.leaf_name();
                self.land = Some(new);
                self.change_leaves(|all| {
                    if let Some(at) = place(all, key) {
                        all.insert(at + 1, Leaf { key: new, from: pdf::From::Blank(size.0 as f64, size.1 as f64), turn: 0, marks: None });
                    }
                }, cx);
            }
            ReadDo::PageFile(key) => self.bring_pages(key, cx),
            _ => {}
        }
    }

    /// Another PDF asked for, and its pages put after one.
    fn bring_pages(&mut self, after: u32, cx: &mut Context<Self>) {
        if self.refuse(cx) {
            return;
        }
        let asked = crate::ask::one("pdf-pages", |name| name.to_ascii_lowercase().ends_with(".pdf"), cx);
        cx.spawn(async move |this, cx| {
            let Some(path) = asked.await else { return };
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let read = cx
                .background_executor()
                .spawn(async move {
                    let doc = file::open(&path, "").map_err(|shut| match shut {
                        Shut::Locked(_) => crate::i18n::tf("{name} is locked with a password.", &[("name", &name)]),
                        Shut::Why(why) => why,
                    })?;
                    let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Base::read(doc.pdf.clone(), &doc.key)));
                    read.ok().and_then(Result::ok).ok_or_else(|| t("This PDF could not be drawn.").to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match read {
                Ok(base) => {
                    let base = Arc::new(base);
                    let new: Vec<Leaf> = (0..base.len()).map(|n| Leaf { key: this.marking.leaf_name(), from: pdf::From::Other(base.clone(), n), turn: 0, marks: None }).collect();
                    this.land = new.first().map(|l| l.key);
                    this.change_leaves(|all| {
                        let at = all.iter().position(|l| l.key == after).map_or(all.len(), |at| at + 1);
                        all.splice(at..at, new);
                    }, cx);
                }
                Err(why) => cx.emit(ReaderEvent::Bad(why)),
            });
        })
        .detach();
    }

    /// A small page let go where it was carried: before the page `to`.
    pub(super) fn leaf_carried(&mut self, carry: &Carry, cx: &mut Context<Self>) {
        let (from, to) = (carry.from, carry.to);
        if !carry.moved || to == from || to == from + 1 {
            return;
        }
        self.change_leaves(|all| {
            if from < all.len() && to <= all.len() {
                let leaf = all.remove(from);
                all.insert(if to > from { to - 1 } else { to }, leaf);
            }
        }, cx);
    }
}
