//! A PDF's pages as things of their own, from the list beside them: turned, taken out, carried to another place, and others put in, bare or from another file.

use file_core::pdf_marks::{self as pdf, Base, Leaf};

use super::*;
use crate::i18n::phrase;
use crate::panel::Carry;

impl Reader {
    /// The pages changed as a list: refused, and said, where the file is not to be.
    pub(super) fn change_leaves(&mut self, make: impl FnOnce(&mut Vec<Leaf>), cx: &mut Context<Self>) {
        if self.refuse_pages(cx) {
            return;
        }
        self.marking.chosen = None;
        self.marking.card = None;
        self.change(None, |edits| make(Arc::make_mut(&mut edits.leaves)), cx);
    }

    /// ⌘L and ⌘R: the pages chosen turned in the file, else all of them as they are seen.
    pub(crate) fn turn_key(&mut self, quarters: u8, cx: &mut Context<Self>) {
        match self.picked_places().first().and_then(|p| self.doc()?.leaves.get(*p)).map(|l| l.0) {
            Some(leaf) if self.contact.on || self.picked.len() > 1 => {
                let turned: HashSet<u32> = self.acted(leaf).into_iter().collect();
                self.change_leaves(|all| all.iter_mut().filter(|l| turned.contains(&l.key)).for_each(|l| l.turn = (l.turn + quarters) % 4), cx);
            }
            _ => self.turn_by(quarters, cx),
        }
    }

    /// Whether its pages are not to be changed, which is said.
    pub(super) fn refuse_pages(&mut self, cx: &mut Context<Self>) -> bool {
        self.refuse(cx) || !self.marking.may().pages && self.forbidden(super::owner::Forbid::Change, cx)
    }

    /// What a right click on a small page offers, for all that are chosen where it is one of them.
    pub(super) fn leaf_menu(&mut self, page: usize, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(leaf) = self.doc().and_then(|d| d.leaves.get(page)).map(|l| l.0) else { return };
        // As anywhere, one not among those chosen is chosen in their place.
        if !self.picked.has(leaf) && !self.picked.is_empty() {
            self.pick(page, Default::default(), cx);
        }
        let several = self.acted(leaf).len();
        let item = |name, what| (name, MenuDo::Read(what, false));
        let rule = || ("", MenuDo::Rule);
        let mut items = vec![item(t("Rotate Left"), ReadDo::PageTurn(leaf, 3)), item(t("Rotate Right"), ReadDo::PageTurn(leaf, 1)), rule()];
        // Only one that is cropped is let out.
        if several == 1 && self.crop_of(leaf).is_some() {
            items.extend([item(t("Remove Crop"), ReadDo::PageWhole(leaf)), rule()]);
        }
        items.extend([item(t("Cut"), ReadDo::PageCut(leaf)), item(t("Copy"), ReadDo::PageCopy(leaf))]);
        if super::picked::copied(cx).is_some() {
            items.push(item(t("Paste"), ReadDo::PagePaste(leaf)));
        }
        items.extend([rule(), item(t("Insert Blank Page"), ReadDo::PageBlank(leaf)), item(t("Insert Pages from a PDF…"), ReadDo::PageFile(leaf)), rule()]);
        items.push(item(if several > 1 { t("Save Pages As…") } else { t("Save This Page As…") }, ReadDo::PageOut(leaf)));
        items.push(item(t("Print…"), ReadDo::PagePrint(leaf)));
        if self.layout.len() > several {
            items.extend([rule(), item(if several > 1 { t("Delete Pages") } else { t("Delete Page") }, ReadDo::PageGone(leaf))]);
        }
        // One page alone cannot be cut from its file.
        if self.layout.len() <= several {
            items.retain(|(_, what)| !matches!(what, MenuDo::Read(ReadDo::PageCut(_), _)));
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
                put(phrase("Protection"), self.protection());
        self.drops.update(cx, |d, cx| d.turn(super::drops::Dropped::About(rows), under, window, cx));
    }

    pub(super) fn leaf_do(&mut self, what: ReadDo, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            ReadDo::PageTurn(key, by) => {
                let turned: HashSet<u32> = self.acted(key).into_iter().collect();
                self.change_leaves(|all| all.iter_mut().filter(|l| turned.contains(&l.key)).for_each(|l| l.turn = (l.turn + by) % 4), cx);
            }
            ReadDo::PageGone(key) => self.cut_pages(key, cx),
            ReadDo::PageCopy(key) => drop(self.copy_pages(key, cx)),
            ReadDo::PageCut(key) => {
                if self.copy_pages(key, cx) {
                    self.cut_pages(key, cx);
                }
            }
            ReadDo::PagePaste(key) => {
                let after = self.acted(key).last().copied();
                self.paste_pages(after, cx);
            }
            ReadDo::PageBlank(key) => {
                // As large as the one it comes after, and standing as that does.
                let after = self.acted(key).last().copied().unwrap_or(key);
                let size = self.doc().and_then(|d| Some(d.sizes[d.place_of(after)?])).unwrap_or((612., 792.));
                let new = self.marking.leaf_name();
                (self.land, self.contact.due) = (Some(new), Some(new));
                self.change_leaves(|all| {
                    if let Some(at) = all.iter().position(|l| l.key == after) {
                        all.insert(at + 1, Leaf::new(new, pdf::From::Blank(size.0 as f64, size.1 as f64)));
                    }
                }, cx);
            }
            ReadDo::PageOut(key) => self.pages_out(key, cx),
            ReadDo::PagePrint(key) => self.print_pages(key, window, cx),
            ReadDo::PageWhole(key) => self.crop(key, None, cx),
            ReadDo::PageFile(key) => {
                let after = self.acted(key).last().copied().unwrap_or(key);
                self.bring_pages(after, cx);
            }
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
                    let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Base::read(doc.pdf.clone(), &doc.given)));
                    read.ok().and_then(Result::ok).ok_or_else(|| t("This PDF could not be drawn.").to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| match read {
                Ok(base) => this.put_pages(Arc::new(base), Some(after), cx),
                Err(why) => cx.emit(ReaderEvent::Bad(why)),
            });
        })
        .detach();
    }

    /// A small page let go where it was carried, before the page `to`, with all that are chosen where it is one of them.
    pub(super) fn leaf_carried(&mut self, carry: &Carry, cx: &mut Context<Self>) {
        let Some(leaf) = self.marking.now.leaves.get(carry.from).map(|l| l.key).filter(|_| carry.moved) else { return };
        let goes: HashSet<u32> = self.acted(leaf).into_iter().collect();
        let to = carry.to;
        self.change_leaves(|all| *all = super::picked::carried(all, |l| goes.contains(&l.key), to), cx);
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
