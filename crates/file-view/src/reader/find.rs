//! The find in a PDF: every page looked in from the one read now, off the
//! main thread, what is found shown as it comes.

use super::*;

use std::sync::atomic::{AtomicBool, AtomicUsize};

use gpui_component::h_flex;
use search::{PageText, Query};

/// How many pages are read at a time for it.
const READERS: usize = 4;

/// Where it is on the page, and whether it is the one gone to.
type Mark = (usize, [f32; 4], bool);

#[derive(Default)]
pub(super) struct Finding {
    pub(super) open: bool,
    case: bool,
    whole: bool,
    /// The words looked for: the field says it changed at a Return too.
    asked: String,
    /// What is found on each page, in characters of its string.
    hits: std::collections::BTreeMap<usize, Vec<Range<u32>>>,
    total: usize,
    /// The page it was begun from, and how many pages in a row from there
    /// have been looked in.
    from: usize,
    done: HashSet<usize>,
    run: usize,
    /// The one gone to: its page, and which of that page's.
    on: Option<(usize, usize)>,
    stop: Arc<AtomicBool>,
    /// The letters each page's are, worked out once.
    letters: RefCell<HashMap<usize, Rc<Vec<Range<usize>>>>>,
}

impl Reader {
    /// Whether the keyboard is in the find.
    pub(crate) fn find_held(&self, window: &Window, cx: &App) -> bool {
        self.find_input.read(cx).focus_handle(cx).is_focused(window)
    }

    pub(crate) fn find_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_open() {
            return;
        }
        self.find.open = true;
        // One line selected is what is looked for.
        let picked = self.sel.filter(|(from, to)| from.0 == to.0 && to.1 - from.1 < 80).and_then(|(from, to)| Some(self.words_of(from.0)?.text(from.1..to.1))).filter(|s| !s.contains('\n') && !s.trim().is_empty());
        self.find_input.update(cx, |s, cx| {
            if let Some(picked) = picked {
                s.set_value(picked, window, cx);
            }
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        self.find_run(cx);
    }

    /// Whether it was open.
    pub(crate) fn find_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.find.open {
            return false;
        }
        self.find.stop.store(true, Ordering::Relaxed);
        self.find = Finding { case: self.find.case, whole: self.find.whole, ..Default::default() };
        window.focus(&self.focus, cx);
        cx.notify();
        true
    }

    /// The field was written in.
    pub(super) fn find_typed(&mut self, cx: &mut Context<Self>) {
        if self.find.open && self.find_input.read(cx).value().as_ref() != self.find.asked {
            self.find_run(cx);
        }
    }

    /// Looks for the field's words from the page read now, anew.
    pub(super) fn find_run(&mut self, cx: &mut Context<Self>) {
        self.find.stop.store(true, Ordering::Relaxed);
        let was = std::mem::take(&mut self.find);
        self.find = Finding { open: was.open, case: was.case, whole: was.whole, from: self.page_now(), ..Default::default() };
        cx.notify();
        let asked = self.find_input.read(cx).value().to_string();
        self.find.asked = asked.clone();
        let (Some(doc), Some(query), true) = (self.doc().cloned(), Query::new(&asked, was.case, was.whole), was.open) else { return };
        let (from, n, stop) = (self.find.from, doc.len(), self.find.stop.clone());
        let next = Arc::new(AtomicUsize::new(0));
        let (tell, mut told) = futures::channel::mpsc::unbounded();
        for _ in 0..READERS.min(n) {
            let (doc, query, stop, next, tell) = (doc.clone(), query.clone(), stop.clone(), next.clone(), tell.clone());
            cx.background_executor()
                .spawn(async move {
                    let doc: &Doc = &doc;
                    let cache = hayro::hayro_interpret::InterpreterCache::new();
                    loop {
                        let k = next.fetch_add(1, Ordering::Relaxed);
                        if k >= n || stop.load(Ordering::Relaxed) {
                            return;
                        }
                        let page = (from + k) % n;
                        let text = doc.texts[page].get_or_init(|| PageText::of(&doc.words_now(page).unwrap_or_else(|| Arc::new(words::read(doc, page, &cache)))));
                        if tell.unbounded_send((page, query.find(text))).is_err() {
                            return;
                        }
                    }
                })
                .detach();
        }
        drop(tell);
        cx.spawn(async move |this, cx| {
            while let Some(first) = told.next().await {
                let mut all = vec![first];
                while let Ok(more) = told.try_recv() {
                    all.push(more);
                }
                let on = this.update(cx, |this, cx| {
                    if !Arc::ptr_eq(&this.find.stop, &stop) {
                        return false;
                    }
                    this.found(all, n, cx);
                    true
                });
                if !matches!(on, Ok(true)) {
                    return;
                }
                // A frame's time for more to come, so a long book is not
                // drawn once a page.
                cx.background_executor().timer(Duration::from_millis(24)).await;
            }
        })
        .detach();
    }

    fn found(&mut self, all: Vec<(usize, Vec<Range<u32>>)>, n: usize, cx: &mut Context<Self>) {
        for (page, hits) in all {
            self.find.done.insert(page);
            if !hits.is_empty() {
                self.find.total += hits.len();
                self.find.hits.insert(page, hits);
            }
        }
        // The first one, once every page before it has been looked in.
        while self.find.run < n && self.find.done.contains(&((self.find.from + self.find.run) % n)) {
            let page = (self.find.from + self.find.run) % n;
            self.find.run += 1;
            if self.find.on.is_none() && self.find.hits.contains_key(&page) {
                self.find.on = Some((page, 0));
                self.find_show(cx);
            }
        }
        cx.notify();
    }

    /// To the next one, or the one before, round the ends.
    pub(super) fn find_step(&mut self, on: bool, cx: &mut Context<Self>) {
        let hits = &self.find.hits;
        if hits.is_empty() || !self.find.open {
            return;
        }
        let (page, ix) = self.find.on.unwrap_or((self.page_now(), 0));
        let here = hits.get(&page).map_or(0, Vec::len);
        let ends = |page: Option<(&usize, &Vec<Range<u32>>)>, last: bool| page.map(|(p, list)| (*p, if last { list.len() - 1 } else { 0 }));
        let to = match on {
            true if self.find.on.is_some() && ix + 1 < here => Some((page, ix + 1)),
            true => ends(hits.range(page + 1..).next(), false).or_else(|| ends(hits.iter().next(), false)),
            false if ix > 0 => Some((page, ix - 1)),
            false => ends(hits.range(..page).next_back(), true).or_else(|| ends(hits.iter().next_back(), true)),
        };
        self.find.on = to;
        self.find_show(cx);
        cx.notify();
    }

    /// Brings the one gone to into view, a little under the top.
    fn find_show(&mut self, cx: &mut Context<Self>) {
        let (Some((page, ix)), Some(doc)) = (self.find.on, self.doc().cloned()) else { return };
        let Some(hit) = self.find.hits.get(&page).and_then(|h| h.get(ix)).cloned() else { return };
        let stop = self.find.stop.clone();
        cx.spawn(async move |this, cx| {
            let size = doc.sizes[page];
            let mark = cx
                .background_executor()
                .spawn(async move {
                    let words = doc.words(page);
                    words.marks(search::letters(&words, &[hit]).into_iter().next()?).into_iter().next()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if !Arc::ptr_eq(&this.find.stop, &stop) || this.find.on != Some((page, ix)) || page >= this.layout.len() {
                    return;
                }
                let Some(mark) = mark else { return };
                let z = this.layout.zoom as f64;
                let b = layout::turn_box(mark, size, this.turn).map(|v| v as f64 * z);
                let [left, top, ..] = this.layout.page(page);
                let (room, (x, y)) = (this.view_room(), this.roll.at());
                let (rw, rh) = (room.0 as f64, room.1 as f64);
                let (x0, x1, y0, y1) = (left + b[0], left + b[2], top + b[1], top + b[3]);
                if x0 < x || x1 > x + rw {
                    this.roll.set(((x0 + x1 - rw) / 2., y));
                }
                if y0 < y + 40. || y1 > y + rh - 40. {
                    this.glide_to(y0 - 110.0_f64.min(rh / 3.), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What is found on the pages in view, as boxes of each page.
    pub(super) fn marks_found(&self, seen: &[(usize, Vec<(u16, u16)>)]) -> Vec<Mark> {
        let mut out = Vec::new();
        if !self.find.open {
            return out;
        }
        for (page, _) in seen {
            let (Some(hits), Some(words)) = (self.find.hits.get(page), self.words_of(*page)) else { continue };
            let letters = self.find.letters.borrow_mut().entry(*page).or_insert_with(|| Rc::new(search::letters(&words, hits))).clone();
            for (ix, range) in letters.iter().enumerate() {
                let on = self.find.on == Some((*page, ix));
                out.extend(words.marks(range.clone()).into_iter().map(|b| (*page, b, on)));
            }
        }
        out
    }

    /// How far out its card is, 0 to 1.
    pub(super) fn find_out(&self, cx: &mut Context<Self>) -> f32 {
        self.motion.amount("find", self.find.open, cx).unwrap_or(if self.find.open { 1. } else { 0. })
    }

    /// The find's card over the pages, as the code editor's is.
    pub(super) fn find_card(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let moving = self.motion.amount("find", self.find.open, cx);
        if self.card <= 0. {
            return None;
        }
        let theme = cx.theme().clone();
        let dark = theme.mode.is_dark();
        let input = self.find_input.read(cx);
        let (focus, asked) = (input.focus_handle(cx), !input.value().trim().is_empty());
        let total = self.find.total;
        let at = self.find.on.map(|(page, ix)| self.find.hits.range(..page).map(|(_, h)| h.len()).sum::<usize>() + ix + 1);
        let over = self.find.run >= self.layout.len();
        let count = match at {
            _ if !asked => String::new(),
            Some(at) => crate::i18n::tf("{n} of {total}", &[("n", &at), ("total", &total)]),
            None if over && total == 0 => t("no matches").into(),
            None => String::new(),
        };
        let none = over && total == 0;
        let any = total > 0;
        let card = h_flex()
            .id("pdf-find")
            .flex_shrink_0()
            .h(px(40.))
            .px(px(6.))
            .gap(px(4.))
            .items_center()
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .shadow_sm()
            .child(
                div()
                    .id("pdf-find-field")
                    .track_focus(&focus)
                    .flex_1()
                    .min_w(px(64.))
                    .h(px(28.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .border_1()
                    .map(|d| if dark { d.bg(theme.muted).border_color(theme.transparent) } else { d.bg(theme.background).border_color(theme.input) })
                    .text_size(px(12.5))
                    .child(gpui_component::input::Input::new(&self.find_input).appearance(false).bordered(false).px(px(0.))),
            )
            .when(!count.is_empty(), |d| d.child(div().flex_shrink_0().px(px(2.)).text_size(px(11.5)).text_color(if none { theme.danger } else { theme.muted_foreground }).child(count)))
            .child(self.small_tool("pdf-find-case", "icons/case-sensitive.svg", t("Match Case").into(), self.find.case, true, cx).on_click(cx.listener(|this, _, window, cx| {
                crate::widgets::swallow_click(window, cx);
                this.find.case = !this.find.case;
                this.find_run(cx);
            })))
            .child(self.small_tool("pdf-find-whole", "icons/whole-word.svg", t("Whole Words").into(), self.find.whole, true, cx).on_click(cx.listener(|this, _, window, cx| {
                crate::widgets::swallow_click(window, cx);
                this.find.whole = !this.find.whole;
                this.find_run(cx);
            })))
            .child(self.small_tool("pdf-find-previous", "icons/chevron-up.svg", t("Previous (⇧↩)").into(), false, any, cx).on_click(cx.listener(|this, _, _, cx| this.find_step(false, cx))))
            .child(self.small_tool("pdf-find-next", "icons/chevron-down.svg", t("Next (↩)").into(), false, any, cx).on_click(cx.listener(|this, _, _, cx| this.find_step(true, cx))))
            .child(self.small_tool("pdf-find-close", "icons/close.svg", t("Close (esc)").into(), false, true, cx).on_click(cx.listener(|this, _, window, cx| {
                this.find_close(window, cx);
            })));
        let shell = div().w_full().flex_shrink_0().overflow_hidden().child(div().w_full().flex_shrink_0().px(px(8.)).pt(px(6.)).pb(px(4.)).child(card));
        Some(match moving {
            Some(k) => shell.max_h(px(self.card)).opacity(k).child(crate::widgets::next_frame()).into_any_element(),
            None => shell.into_any_element(),
        })
    }
}
