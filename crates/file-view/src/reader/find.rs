//! The find in a PDF: every page looked in from the one read now, off the
//! main thread, what is found shown as it comes.

use super::*;

use std::sync::atomic::{AtomicBool, AtomicUsize};

use crate::i18n::phrase;
use gpui_component::{h_flex, Sizable as _};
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
    /// Where the words are looked for from: the page, how far down it, and
    /// the height the view stood at then. Typed on, a word is looked for from
    /// where it was begun, unless the person has scrolled since.
    begun: Option<(usize, f32, f64)>,
    /// Looked for again with the card closed: from which letter on, and
    /// whether it is the one before that is wanted.
    after: Option<Spot>,
    before: bool,
    /// The one to be on again in a file written anew, with nothing moved.
    again: Option<(usize, usize)>,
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
        self.contact_away(None, cx);
        let was = std::mem::replace(&mut self.find.open, true);
        if !was {
            self.find.begun = None;
        }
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
        // The one gone to is what is selected now, as an editor leaves it.
        if let Some(((page, ix), words)) = self.find.on.and_then(|on| Some((on, self.words_of(on.0)?))) {
            if let Some(hit) = self.find.hits.get(&page).and_then(|h| h.get(ix)) {
                if let Some(at) = search::letters(&words, std::slice::from_ref(hit)).into_iter().next() {
                    self.sel = Some(((page, at.start), (page, at.end)));
                }
            }
        }
        self.find = Finding { case: self.find.case, whole: self.find.whole, ..Default::default() };
        window.focus(&self.focus, cx);
        cx.notify();
        true
    }

    /// Looked through for a note's find, whose card is the note's: the same words
    /// again do nothing, and none let it go.
    pub(crate) fn find_for_note(&mut self, words: &str, case: bool, whole: bool, cx: &mut Context<Self>) {
        let open = !words.trim().is_empty();
        if self.is_open() && (self.find.open != open || open && (self.find.asked != words || (self.find.case, self.find.whole) != (case, whole))) {
            (self.find.open, self.find.case, self.find.whole) = (open, case, whole);
            self.given = Some(words.to_string());
            self.find_run(cx);
        }
    }

    pub(crate) fn found_for_note(&self) -> usize {
        if self.find.open { self.find.total } else { 0 }
    }

    /// The nth match gone to, or none stood on.
    pub(crate) fn find_nth(&mut self, n: Option<usize>, cx: &mut Context<Self>) {
        let mut left = n.unwrap_or(usize::MAX);
        self.find.on = self.find.hits.iter().find_map(|(page, hits)| {
            let here = left < hits.len();
            let at = (*page, left);
            left = left.saturating_sub(hits.len());
            here.then_some(at)
        });
        self.find_show(true, cx);
        cx.notify();
    }

    /// The field was written in.
    pub(super) fn find_typed(&mut self, cx: &mut Context<Self>) {
        if self.find.open && self.find_input.read(cx).value().as_ref() != self.find.asked {
            self.find_run(cx);
        }
    }

    /// ⌘G and ⇧⌘G: to the next one or the one before, and with the card
    /// closed the last words looked for are, from what is selected.
    pub(super) fn find_key(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.find.open || !self.is_open() || self.find_input.read(cx).value().trim().is_empty() {
            return self.find_step(on, cx);
        }
        self.find.open = true;
        self.find.begun = None;
        self.find_run(cx);
        if let Some((from, to)) = self.sel {
            let after = if on { to } else { from };
            (self.find.from, self.find.after) = (after.0, Some(after));
        }
        self.find.before = !on;
    }

    /// The file was written anew: looked through again, the one gone to
    /// still the one, and the view where it is.
    pub(super) fn find_again(&mut self, cx: &mut Context<Self>) {
        let on = self.find.on.or(self.find.again);
        self.find_run(cx);
        if let Some(on) = on.filter(|_| self.find.open) {
            self.find.again = Some(on);
        }
    }

    /// Looks for the field's words anew, from where they were begun.
    pub(super) fn find_run(&mut self, cx: &mut Context<Self>) {
        self.find.stop.store(true, Ordering::Relaxed);
        let was = std::mem::take(&mut self.find);
        let here = self.heading_for();
        let begun = was.begun.filter(|(.., at)| (at - here).abs() < 1.).unwrap_or_else(|| {
            let page = self.layout.nearest(0., here.max(0.)).min(self.layout.len().saturating_sub(1));
            let top = if self.layout.len() == 0 { 0. } else { self.layout.page(page)[1] };
            (page, ((here - top) / self.layout.zoom(page).max(0.01) as f64) as f32, here)
        });
        self.find = Finding { open: was.open, case: was.case, whole: was.whole, from: begun.0, begun: Some(begun), ..Default::default() };
        cx.notify();
        let asked = self.given.clone().unwrap_or_else(|| self.find_input.read(cx).value().to_string());
        self.find.asked = asked.clone();
        let (Some(doc), Some(query), true) = (self.doc().cloned(), Query::new(&asked, was.case, was.whole), was.open) else { return };
        self.find.from = self.find.from.min(doc.len() - 1);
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
        if self.framed {
            return cx.notify();
        }
        if let Some((page, ix)) = self.find.again.filter(|(page, _)| self.find.done.contains(page)) {
            self.find.again = None;
            self.find.on = self.find.hits.get(&page).map(|h| (page, ix.min(h.len() - 1)));
        }
        // The first one from there on, once every page before it has been
        // looked in: those over it on its own page come after all the rest.
        while self.find.run < n && self.find.done.contains(&((self.find.from + self.find.run) % n)) {
            let page = (self.find.from + self.find.run) % n;
            self.find.run += 1;
            if self.find.on.is_none() && self.find.again.is_none() {
                let first = if self.find.run == 1 { self.first_under(page) } else { self.find.hits.get(&page).map(|_| 0) };
                self.find.on = first.map(|ix| (page, ix));
                if !self.find.before {
                    self.find_show(false, cx);
                }
            }
        }
        if self.find.run >= n && self.find.on.is_none() && self.find.again.is_none() && self.find.hits.contains_key(&self.find.from) {
            self.find.on = Some((self.find.from, 0));
            self.find_show(false, cx);
        }
        if self.find.run >= n && std::mem::take(&mut self.find.before) {
            self.find_step(false, cx);
        }
        cx.notify();
    }

    /// Which of a page's matches is the first at or under where the find
    /// began: none where all of them are over it.
    fn first_under(&self, page: usize) -> Option<usize> {
        let hits = self.find.hits.get(&page)?;
        let (Some((_, down, _)), Some(words), true) = (self.find.begun, self.words_of(page), self.turn == 0) else { return Some(0) };
        let mut at = search::letters(&words, hits).into_iter();
        if let Some((_, letter)) = self.find.after {
            return at.position(|at| at.start >= letter);
        }
        at.position(|at| words.marks(at).first().is_some_and(|b| b[1] >= down))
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
        (self.find.on, self.find.again) = (to, None);
        self.find_show(true, cx);
        cx.notify();
    }

    /// Brings the one gone to into view (`sight.rs`).
    fn find_show(&mut self, stepped: bool, cx: &mut Context<Self>) {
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
                // Its own mark, with no selection's color over it.
                this.sel = None;
                let z = this.layout.zoom(page) as f64;
                let b = layout::turn_box(mark, size, this.turn).map(|v| v as f64 * z);
                let [left, top, ..] = this.layout.page(page);
                let ((x, y), rw) = (this.roll.at(), this.view_room().0 as f64);
                let (x0, x1, y0, y1) = (left + b[0], left + b[2], top + b[1], top + b[3]);
                if x0 < x || x1 > x + rw {
                    this.roll.set(((x0 + x1 - rw) / 2., y));
                }
                if let Some(to) = this.jump_for(y0, y1) {
                    this.glide_to(to, cx);
                }
                // Typed on, the words are looked for from where they were
                // begun; gone to by hand, from this one.
                let at = this.heading_for();
                this.find.begun = this.find.begun.map(|(from, down, _)| if stepped { (page, mark[1] - 1., at) } else { (from, down, at) });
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

    /// The find's card, over the pages at their top right, as every other kind's is.
    pub(super) fn find_card(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::widgets::{card_button, find_card};
        let moving = self.motion.amount("find", self.find.open, cx);
        // There from the first frame of its coming, clear as it is: its field
        // has the keyboard already, and a product that finds the keyboard on
        // nothing drawn takes it back.
        if self.card <= 0. && !self.find.open || self.framed {
            return None;
        }
        let theme = cx.theme().clone();
        let empty = self.find_input.read(cx).value().trim().is_empty();
        let total = self.find.total;
        let at = self.find.on.map(|(page, ix)| self.find.hits.range(..page).map(|(_, h)| h.len()).sum::<usize>() + ix + 1);
        let over = self.find.run >= self.layout.len();
        let figure = match at {
            _ if empty => String::new(),
            Some(at) => format!("{at} / {total}"),
            None if over && total == 0 => "0".into(),
            None => String::new(),
        };
        let any = total > 0;
        let b = |id: &'static str, icon: &'static str, words: &'static str, on: bool, live: bool| card_button(id, icon, t(words), on, live, &theme);
        let (field, apart) = crate::widgets::find_field(self.view_room().0, 3, 2);
        let mut options = vec![b("pdf-find-case", "icons/case-sensitive.svg", phrase("Match Case"), self.find.case, true).on_click(cx.listener(|this, _, _, cx| {
                this.find.case = !this.find.case;
                this.find_run(cx);
            })).into_any_element(), b("pdf-find-whole", "icons/whole-word.svg", phrase("Whole Word"), self.find.whole, true).on_click(cx.listener(|this, _, _, cx| {
                this.find.whole = !this.find.whole;
                this.find_run(cx);
            })).into_any_element()];
        let top = h_flex()
            .gap(px(2.))
            .child(div().w(px(field)).child(gpui_component::input::Input::new(&self.find_input).small().focus_bordered(false).suffix(div().pl(px(6.)).text_size(px(11.)).text_color(theme.muted_foreground).child(figure))))
            .children(if apart { Vec::new() } else { std::mem::take(&mut options) })
            .child(b("pdf-find-previous", "icons/chevron-up.svg", phrase("Previous (⇧⌘G)"), false, any).on_click(cx.listener(|this, _, _, cx| this.find_step(false, cx))))
            .child(b("pdf-find-next", "icons/chevron-down.svg", phrase("Next (⌘G)"), false, any).on_click(cx.listener(|this, _, _, cx| this.find_step(true, cx))))
            .child(b("pdf-find-close", "icons/close.svg", phrase("Close"), false, true).on_click(cx.listener(|this, _, window, cx| {
                this.find_close(window, cx);
            })));
        let card = find_card("pdf-find", 10., &theme)
            // The field passes Return on; unheard, it came back as a press of its own and stepped twice.
            .on_action(|_: &gpui_component::input::Enter, _, _| {})
            .child(top)
            .children(crate::widgets::find_options(apart, 0., options));
        Some(match moving {
            Some(k) => card.opacity(k).child(crate::widgets::next_frame()).into_any_element(),
            None => card.into_any_element(),
        })
    }
}
