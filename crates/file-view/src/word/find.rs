//! Finding in a Word document: the card over its corner, every place with
//! the words marked on its page, and putting others in their place. The
//! looking is the engine's.

use gpui_component::input::{InputEvent, InputState};

use super::*;
use crate::widgets::{card_button, find_card};
use wordcraft_doc::StoryRef;
use wordcraft_engine::Selection;

pub(super) struct FindBar {
    pub(super) open: bool,
    with_open: bool,
    words: Entity<InputState>,
    with: Entity<InputState>,
    case: bool,
    whole: bool,
    /// Every place found, for the revision and what was asked of it.
    hits: Option<(u64, Value, Rc<Vec<(Pos, Pos)>>)>,
}

/// Places on the pages.
pub(super) type Spots = Rc<Vec<(usize, wordcraft_geom::Rect)>>;

/// The body's first place and last on the pages in view and one either side.
pub(super) fn body_in(layout: &DocLayout, (first, last): (usize, usize)) -> Option<(Pos, Pos)> {
    let (first, last) = (first.saturating_sub(1), (last + 1).min(layout.pages.len().checked_sub(1)?));
    let foot = &layout.pages[last];
    Some((layout.hit(first, 0., 0., StoryRef::Body)?, layout.hit(last, foot.w, foot.h, StoryRef::Body)?))
}

impl FindBar {
    pub(super) fn new(window: &mut Window, cx: &mut Context<WordPane>, subs: &mut Vec<Subscription>) -> Self {
        let words = cx.new(|cx| InputState::new(window, cx).placeholder(t("Find")));
        let with = cx.new(|cx| InputState::new(window, cx).placeholder(t("Replace")));
        subs.push(cx.subscribe_in(&words, window, |this, _, ev: &InputEvent, _, cx| match ev {
            InputEvent::Change => this.find_again(cx),
            InputEvent::PressEnter { shift, .. } => this.find_step(!*shift, cx),
            _ => {}
        }));
        subs.push(cx.subscribe_in(&with, window, |this, _, ev: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.replace(false, cx);
            }
        }));
        FindBar { open: false, with_open: false, words, with, case: false, whole: false, hits: None }
    }
}

impl WordPane {
    /// ⌘F, and ⌥⌘F with the row that replaces. Words selected on one line
    /// are what is looked for.
    pub fn find_open(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.session.selected_text();
        self.find.open = true;
        self.find.with_open |= replace;
        self.find.words.update(cx, |s, cx| {
            if !chosen.is_empty() && chosen.chars().count() < 80 && !chosen.contains('\n') {
                s.set_value(chosen, window, cx);
            }
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        self.find_again(cx);
    }

    /// A press on a Find or a Replace button: the find out, or, out already,
    /// away. Replace with the find out and no replace row puts the row out.
    pub(crate) fn find_turn(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.open && (!replace || self.find.with_open) {
            self.find_close(window, cx);
        } else {
            self.find_open(replace, window, cx);
        }
    }

    pub(crate) fn replacing(&self) -> bool {
        self.find.open && self.find.with_open
    }

    /// Whether the keyboard is in the find.
    pub(crate) fn find_held(&self, window: &Window, cx: &App) -> bool {
        [&self.find.words, &self.find.with].iter().any(|f| f.read(cx).focus_handle(cx).is_focused(window))
    }

    pub(crate) fn finding(&self) -> bool {
        self.find.open
    }

    pub(crate) fn find_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// ⌘G and ⇧⌘G, wherever the keyboard is: the next place of what was looked for last, or the find itself while nothing was.
    pub(super) fn find_key(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.words.read(cx).value().is_empty() {
            self.find_open(false, window, cx);
        } else {
            self.find_step(on, cx);
        }
    }

    /// Tab in the card: from the words looked for to those put in their place, and back.
    pub(super) fn find_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let on = self.find.words.read(cx).focus_handle(cx).is_focused(window) && self.find.with_open;
        let field = if on { &self.find.with } else { &self.find.words };
        field.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
    }

    /// What is asked of the engine.
    fn find_asks(&self, cx: &App) -> Value {
        json!({"text": self.find.words.read(cx).value().to_string(), "matchCase": self.find.case, "wholeWord": self.find.whole, "special": false})
    }

    /// Every place with the words, in the text and then in each header,
    /// footer, note and text box that is on a page. Looked for again when the
    /// document or what is asked has changed.
    pub(super) fn hits(&mut self, cx: &App) -> Rc<Vec<(Pos, Pos)>> {
        let asks = self.find_asks(cx);
        let rev = self.session.rev();
        if let Some((of, asked, hits)) = &self.find.hits {
            if (*of, asked) == (rev, &asks) {
                return hits.clone();
            }
        }
        let mut hits = Vec::new();
        if asks["text"].as_str().is_some_and(|w| !w.is_empty()) {
            let layout = self.session.layout();
            let parts = self.session.doc.parts.keys().map(|id| StoryRef::Part(*id));
            let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body).chain(parts).collect();
            let was = self.session.sel.clone();
            for story in stories {
                let start = self.session.doc.start_of(story);
                if layout.caret_on(&start, 0).is_none() {
                    continue;
                }
                // The engine looks where the caret is.
                self.session.sel = Selection::caret(start);
                if self.session.run("edit.find", &asks).is_ok() {
                    hits.append(&mut self.session.find.results);
                }
            }
            self.session.sel = was;
        }
        let hits = Rc::new(hits);
        self.find.hits = Some((rev, asks, hits.clone()));
        hits
    }

    /// Where the places found stand on the pages in view, for the find while it is out: a word on every line of three hundred pages took half a second to look up whole.
    pub(super) fn found_rects(&mut self, layout: &DocLayout, view: (usize, usize), cx: &App) -> Spots {
        if !self.find.open {
            return Default::default();
        }
        let hits = self.hits(cx);
        let of_body = hits.partition_point(|(a, _)| a.story == StoryRef::Body);
        let (body, rest) = hits.split_at(of_body);
        let body = match body_in(layout, view) {
            Some((from, to)) => &body[body.partition_point(|(_, b)| *b < from)..body.partition_point(|(a, _)| *a <= to)],
            None => body,
        };
        Rc::new(body.iter().chain(rest).flat_map(|(a, b)| layout.selection_rects(&self.session.doc, a, b, self.session.page_hint)).collect())
    }

    /// The place found that is chosen, while the find is out.
    pub(super) fn stands_on(&mut self, cx: &App) -> Option<(Pos, Pos)> {
        if !self.find.open {
            return None;
        }
        let sel = self.session.sel.ordered();
        self.hits(cx).contains(&sel).then_some(sel)
    }

    /// One place found is selected and brought into view.
    pub(super) fn go_to_hit(&mut self, hit: (Pos, Pos), cx: &mut Context<Self>) {
        let was = self.session.sel.focus.clone();
        if was.story == StoryRef::Body && hit.0.story != StoryRef::Body {
            self.body_at = Some(was);
        }
        self.session.close_typing();
        self.settle_composing();
        self.session.math = None;
        if let Some(caret) = self.session.layout().caret_on(&hit.0, self.session.page_hint) {
            self.session.page_hint = caret.page;
        }
        self.session.sel = Selection { anchor: hit.0, focus: hit.1 };
        self.after_with(View::Place, cx);
    }

    /// The place after one, or the one it is at, round to the first.
    fn hit_from(hits: &[(Pos, Pos)], at: &Pos) -> usize {
        // A story's places are together, in the order they stand.
        hits.iter().position(|(a, _)| a.story == at.story && a >= at).or_else(|| hits.iter().rposition(|(a, _)| a.story == at.story).map(|i| (i + 1) % hits.len())).unwrap_or(0)
    }

    pub(super) fn find_again(&mut self, cx: &mut Context<Self>) {
        let hits = self.hits(cx);
        // From where the words being typed were found so far, so a letter
        // more does not go on to the next.
        let at = self.session.sel.ordered().0;
        match hits.get(Self::hit_from(&hits, &at)) {
            Some(hit) => self.go_to_hit(hit.clone(), cx),
            None => {
                self.session.sel = Selection::caret(at);
                cx.notify();
            }
        }
    }

    pub(super) fn find_step(&mut self, on: bool, cx: &mut Context<Self>) {
        let hits = self.hits(cx);
        if hits.is_empty() {
            return;
        }
        let (from, to) = self.session.sel.ordered();
        let next = match hits.iter().position(|(a, b)| (a, b) == (&from, &to)) {
            Some(i) => (i + if on { 1 } else { hits.len() - 1 }) % hits.len(),
            None if on => Self::hit_from(&hits, &to),
            None => (Self::hit_from(&hits, &from) + hits.len() - 1) % hits.len(),
        };
        self.go_to_hit(hits[next].clone(), cx);
    }

    fn replace(&mut self, all: bool, cx: &mut Context<Self>) {
        let mut asks = self.find_asks(cx);
        let hits = self.hits(cx);
        if hits.is_empty() {
            return;
        }
        asks["with"] = json!(self.find.with.read(cx).value().to_string());
        if !all {
            let sel = self.session.sel.ordered();
            if hits.contains(&sel) {
                self.run_to("edit.replace", asks, Some(View::Stays), cx);
            }
            return self.find_again(cx);
        }
        // Story by story, one step of undo for all of them.
        let was = self.session.sel.clone();
        let mut stories: Vec<StoryRef> = hits.iter().map(|(a, _)| a.story).collect();
        stories.dedup();
        let mut done = 0;
        for story in stories {
            self.session.sel = Selection::caret(self.session.doc.start_of(story));
            if done > 0 {
                self.session.join_next_undo();
            }
            if self.session.run("edit.replaceAll", &asks).is_ok() {
                done += hits.iter().filter(|(a, _)| a.story == story).count();
            }
        }
        self.session.sel = Selection::caret(self.session.doc.clamp(&was.ordered().0));

        cx.emit(WordEvent::Done(crate::i18n::count(done, "{n} place changed.", "{n} places changed.")));
        self.after_with(View::Stays, cx);
    }

    pub(super) fn render_find(&mut self, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.find.open {
            return None;
        }
        let empty = self.find.words.read(cx).value().is_empty();
        let hits = self.hits(cx);
        let n = hits.len();
        let here = self.session.sel.ordered().0;
        let at = hits.iter().position(|(a, _)| *a == here).map_or(0, |i| i + 1);
        let figure = if empty { String::new() } else if n == 0 { "0".into() } else { format!("{at} / {n}") };
        let b = |id: &'static str, icon: &'static str, words: &'static str, on: bool, live: bool| card_button(id, icon, t(words), on, live, theme);
        let (field, apart) = crate::widgets::find_field(f32::from(self.scroll.bounds().size.width), 4, 2);
        let mut options = vec![b("word-find-case", "icons/case-sensitive.svg", phrase("Match Case"), self.find.case, true).on_click(cx.listener(|this, _, _, cx| {
                this.find.case = !this.find.case;
                this.find_again(cx);
            })).into_any_element(), b("word-find-whole", "icons/whole-word.svg", phrase("Whole Word"), self.find.whole, true).on_click(cx.listener(|this, _, _, cx| {
                this.find.whole = !this.find.whole;
                this.find_again(cx);
            })).into_any_element()];
        let top = h_flex()
            .gap(px(2.))
            .child(b("word-find-more", if self.find.with_open { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" }, phrase("Replace"), false, true).on_click(cx.listener(|this, _, _, cx| {
                this.find.with_open = !this.find.with_open;
                cx.notify();
            })))
            .child(div().w(px(field)).child(crate::widgets::find_input(&self.find.words).suffix(div().pl(px(6.)).text_size(px(crate::touch::by(11., 13.))).text_color(theme.muted_foreground).child(figure))))
            .children(if apart { Vec::new() } else { std::mem::take(&mut options) })
            .child(b("word-find-up", "icons/chevron-up.svg", phrase("Previous (⇧⌘G)"), false, n > 0).on_click(cx.listener(|this, _, _, cx| this.find_step(false, cx))))
            .child(b("word-find-down", "icons/chevron-down.svg", phrase("Next (⌘G)"), false, n > 0).on_click(cx.listener(|this, _, _, cx| this.find_step(true, cx))))
            .child(b("word-find-close", "icons/close.svg", phrase("Close"), false, true).on_click(cx.listener(|this, _, window, cx| this.find_close(window, cx))));
        let under = self.find.with_open.then(|| {
            h_flex()
                .gap(px(2.))
                .pl(px(crate::widgets::FIND_STEP))
                .child(div().w(px(field)).child(crate::widgets::find_input(&self.find.with)))
                .child(b("word-replace", "icons/replace.svg", phrase("Replace"), false, n > 0).on_click(cx.listener(|this, _, _, cx| this.replace(false, cx))))
                .child(b("word-replace-all", "icons/replace-all.svg", phrase("Replace All"), false, n > 0).on_click(cx.listener(|this, _, _, cx| this.replace(true, cx))))
        });
        Some(
            find_card("word-find", 10., theme)
                .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                    let k = &e.keystroke;
                    if k.key == "escape" {
                        this.find_close(window, cx);
                        cx.stop_propagation();
                    } else if k.key == "enter" {
                        // Its field has heard it.
                        cx.stop_propagation();
                    }
                }))
                .child(top)
                .children(crate::widgets::find_options(apart, crate::widgets::FIND_STEP, options))
                .children(under)
                .into_any_element(),
        )
    }
}
