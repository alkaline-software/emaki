//! A PDF's pages as things of their own, from the list beside them: turned, taken out, carried to another place, and others put in, bare or from another file.

use file_core::pdf_marks::{self as pdf, Base, Leaf};

use super::*;
use crate::i18n::phrase;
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
            item(t("Remove Crop"), ReadDo::PageWhole(leaf)),
            ("", MenuDo::Rule),
            item(t("Insert Blank Page"), ReadDo::PageBlank(leaf)),
            item(t("Insert Pages from a PDF…"), ReadDo::PageFile(leaf)),
            ("", MenuDo::Rule),
            item(t("Save This Page As…"), ReadDo::PageOut(leaf)),
        ];
        // Only one that is cropped is let out.
        if self.crop_of(leaf).is_none() {
            items.drain(3..5);
        }
        if self.layout.len() > 1 {
            items.push(("", MenuDo::Rule));
            items.push(item(t("Delete Page"), ReadDo::PageGone(leaf)));
        }
        cx.emit(ReaderEvent::Menu(at, items));
    }

    /// The whole paper of a page that shows a part of it alone.
    fn crop_of(&self, leaf: u32) -> Option<[f64; 4]> {
        let (doc, (_, base)) = (self.doc()?, self.marking.base.as_ref()?);
        let whole = match self.marking.now.leaves.iter().find(|l| l.key == leaf).map(|l| &l.from)? {
            pdf::From::Page(n) => base.whole_paper(*n),
            pdf::From::Other(other, n) => other.whole_paper(*n),
            // What is drawn over was cropped before it.
            pdf::From::Redrawn(other, ..) => other.whole_paper(0),
            pdf::From::Blank(w, h) => [0., 0., *w, *h],
        };
        let now = self.paper(doc.place_of(leaf)?);
        (now[0] > whole[0] + 0.5 || now[1] > whole[1] + 0.5 || now[2] < whole[2] - 0.5 || now[3] < whole[3] - 0.5).then_some(whole)
    }

    /// A page showing a part of its paper, or all of it again.
    pub(super) fn crop(&mut self, leaf: u32, to: Option<[f64; 4]>, cx: &mut Context<Self>) {
        let Some(to) = to.or_else(|| self.crop_of(leaf)) else { return };
        self.change_leaves(|all| {
            if let Some(l) = all.iter_mut().find(|l| l.key == leaf) {
                l.crop = Some(to);
            }
        }, cx);
    }

    /// A page marked to be found again, or no more: kept with the file's place, by its number.
    pub(crate) fn bookmark(&mut self, page: usize, cx: &mut Context<Self>) {
        let marks = &mut self.kept.marks;
        match marks.binary_search(&page) {
            Ok(at) => drop(marks.remove(at)),
            Err(at) => marks.insert(at, page),
        }
        let kept = self.kept.clone();
        places::kept().put(&self.path, kept);
        cx.background_executor().spawn(async { places::write() }).detach();
        cx.notify();
    }

    /// What the file says of itself, in names and what they are.
    pub(crate) fn about(&mut self, under: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc().cloned() else { return };
        let mut rows: Vec<(SharedString, SharedString)> = Vec::new();
        let mut put = |name: &'static str, what: Option<String>| rows.extend(what.map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).map(|w| (t(name).into(), w.into())));
        let said = doc.said();
        let day = |when: &Option<String>| when.as_deref().map(super::over::day_of);
        put(phrase("Title"), said.title.clone());
        put(phrase("Author"), said.author.clone());
        put(phrase("Subject"), said.subject.clone());
        put(phrase("Keywords"), said.keywords.clone());
        put(phrase("Pages"), Some(doc.len().to_string()));
        put(phrase("Page Size"), doc.sizes.get(self.page_now()).map(|(w, h)| size_said(*w, *h)));
        put(phrase("File Size"), std::fs::metadata(&self.path).ok().map(|m| bytes_said(m.len())));
        put(phrase("Created"), day(&said.made));
        put(phrase("Changed"), day(&said.changed));
        put(phrase("Made With"), said.with.clone());
        put(phrase("PDF Version"), Some(said.version.clone()));
        let may = self.marking.base.as_ref().map(|(_, b)| b.may());
        put(phrase("Protection"), (!doc.key.is_empty()).then(|| t("Password").into()).or_else(|| may.filter(|m| !m.mark).map(|_| t("No changes allowed").into())));
        self.drops.update(cx, |d, cx| d.turn(super::drops::Dropped::About(rows), under, window, cx));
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
                        all.insert(at + 1, Leaf::new(new, pdf::From::Blank(size.0 as f64, size.1 as f64)));
                    }
                }, cx);
            }
            ReadDo::PageOut(key) => self.page_out(key, cx),
            ReadDo::PageWhole(key) => self.crop(key, None, cx),
            ReadDo::PageFile(key) => self.bring_pages(key, cx),
            _ => {}
        }
    }

    /// One page as it is now, a file of its own with nothing of the others in it.
    fn page_out(&mut self, key: u32, cx: &mut Context<Self>) {
        let (Some((_, base)), Some(page)) = (self.marking.base.clone(), self.doc().and_then(|d| d.place_of(key))) else { return };
        let mut edits = self.marking.now.clone();
        Arc::make_mut(&mut edits.leaves).retain(|l| l.key == key);
        let stem = self.path.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let asked = crate::ask::place("pdf-page-out", t("Save This Page As…"), format!("{stem} {}.pdf", page + 1), self.path.parent().map(Path::to_path_buf), cx);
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
                    let new: Vec<Leaf> = (0..base.len()).map(|n| Leaf::new(this.marking.leaf_name(), pdf::From::Other(base.clone(), n))).collect();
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

/// A page's size in millimeters or inches, by where the person is.
fn size_said(w: f32, h: f32) -> String {
    let region = crate::sys::locale();
    let inches = ["US", "CA", "LR", "MM"].iter().any(|r| region.ends_with(r));
    let of = |v: f32| if inches { format!("{:.2}", v / 72.).trim_end_matches('0').trim_end_matches('.').to_string() } else { format!("{:.0}", v / 72. * 25.4) };
    format!("{} × {} {}", of(w), of(h), if inches { "in" } else { "mm" })
}

fn bytes_said(n: u64) -> String {
    match n {
        0..1_000 => format!("{n} B"),
        1_000..1_000_000 => format!("{:.0} KB", n as f64 / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1} MB", n as f64 / 1e6),
        _ => format!("{:.2} GB", n as f64 / 1e9),
    }
}
