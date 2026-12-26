//! Finding in a deck: the card over the slide's corner, every place on the
//! slide showing marked, and putting other words in their place. The places
//! are read in the deck's order (`place::find`): the slides, their shapes,
//! a table's cells, a group's shapes, and each slide's notes after it.

use deckcraft_engine::geom::Point as At2;
use gpui_component::input::Input;
use gpui_component::Sizable as _;

use super::place::Place;
use super::*;
use crate::widgets::{card_button, find_card};

/// The places on a slide marked, at most.
const MARKED: usize = 500;

pub(super) struct Finder {
    pub(super) open: bool,
    with_open: bool,
    pub(super) words: Entity<InputState>,
    with: Entity<InputState>,
    case: bool,
    whole: bool,
    found: Vec<place::Found>,
    at: usize,
    /// Whether the one at `at` is in a slide's notes and selected there, where the deck's own selection says nothing of it.
    noted: bool,
    /// The deck the places are in, and none before anything was looked for.
    of: Option<Arc<Presentation>>,
    /// The places on the slide showing as they are marked.
    lit: RefCell<Option<(Arc<Presentation>, usize, Rc<Vec<(usize, [At2; 4])>>)>>,
}

impl Finder {
    pub(super) fn new(window: &mut Window, cx: &mut Context<DeckPane>, subs: &mut Vec<Subscription>) -> Self {
        let words = cx.new(|cx| InputState::new(window, cx).placeholder(t("Find")));
        let with = cx.new(|cx| InputState::new(window, cx).placeholder(t("Replace")));
        subs.push(cx.subscribe_in(&words, window, |this, _, e: &InputEvent, window, cx| match e {
            InputEvent::Change => this.find_run(true, window, cx),
            InputEvent::PressEnter { shift, .. } => this.find_step(if *shift { -1 } else { 1 }, window, cx),
            _ => {}
        }));
        subs.push(cx.subscribe_in(&with, window, |this, _, e: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = e {
                this.replace(false, window, cx);
            }
        }));
        Finder { open: false, with_open: false, words, with, case: false, whole: false, found: Vec::new(), at: 0, noted: false, of: None, lit: Default::default() }
    }

    /// Looked for in another deck: what was found is nowhere now.
    pub(super) fn forget(&mut self) {
        (self.found, self.at, self.noted, self.of) = (Vec::new(), 0, false, None);
        *self.lit.borrow_mut() = None;
    }
}

/// Which of the places is the next from here, or the one before, round the ends. `here` is what is selected, from and to: on one of them it is the one beside that.
fn beside(found: &[place::Found], here: (Place, Place), by: isize) -> usize {
    let after = |p: &Place| found.iter().position(|f| f.place() >= *p);
    let n = found.len().max(1);
    match found.iter().position(|f| f.place() == here.0 && f.to == here.1.3) {
        Some(i) => (i as isize + by).rem_euclid(n as isize) as usize,
        None if by > 0 => after(&here.1).unwrap_or(0),
        None => (after(&here.0).unwrap_or(n) + n - 1) % n,
    }
}

/// A place in a slide's notes in the text of their field.
fn bytes(text: &str, f: &place::Found) -> std::ops::Range<usize> {
    let byte = |(line, ch): At| {
        let start: usize = text.split('\n').take(line).map(|l| l.len() + 1).sum();
        start + text.get(start..).unwrap_or_default().chars().take(ch).map(char::len_utf8).sum::<usize>()
    };
    byte(f.from)..byte(f.to)
}

impl DeckPane {
    pub fn find_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_open_with(false, window, cx);
    }

    /// ⌘F, and with the row that replaces. Words selected on one line are what is looked for.
    pub fn find_open_with(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = true;
        self.find.with_open |= replace;
        let words = self.state().zip(self.writing()).filter(|(_, t)| t.is_range()).and_then(|(st, t)| {
            let (a, b) = t.ordered();
            Some(edit::text_range(place::body(st, t)?, a, b)).filter(|w| !w.contains(['\n', '\u{b}']) && w.chars().count() < 80)
        });
        self.find.words.update(cx, |s, cx| {
            if let Some(words) = words {
                s.set_value(words, window, cx);
            }
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        self.find_run(false, window, cx);
    }

    /// A press on the Find button: the find out, or, out already, away.
    pub(crate) fn find_turn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.open {
            self.find_close(window, cx);
        } else {
            self.find_open(window, cx);
        }
    }

    /// Whether the keyboard is in the find.
    pub(crate) fn find_held(&self, window: &Window, cx: &App) -> bool {
        [&self.find.words, &self.find.with].iter().any(|f| f.read(cx).focus_handle(cx).is_focused(window))
    }

    pub(crate) fn finding(&self) -> bool {
        self.find.open
    }

    pub fn replacing(&self) -> bool {
        self.find.open && self.find.with_open
    }

    pub(crate) fn find_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = false;
        self.take_side(Side::Stage, window, cx);
        cx.notify();
    }

    /// Where what is selected begins and ends, in the order the find reads a deck. With no words selected it is the beginning of the slide showing.
    fn find_from(&self) -> (Place, Place) {
        let slide = self.slide();
        if let Some(f) = self.find.found.get(self.find.at).filter(|f| self.find.noted && f.slide == slide && self.writing().is_none()) {
            let (slide, turn, cell, _) = f.place();
            return (f.place(), (slide, turn, cell, f.to));
        }
        let top = (slide, 0, (0, 0), (0, 0));
        let Some((st, t)) = self.state().zip(self.writing()) else { return (top, top) };
        let (turn, cell, (from, to)) = (place::turn(st.shapes(), t.shape), t.cell.unwrap_or_default(), t.ordered());
        ((slide, turn, cell, from), (slide, turn, cell, to))
    }

    /// The places of the words in the field, and the first at or after what is selected, gone to where `go` says.
    pub(super) fn find_run(&mut self, go: bool, window: &mut Window, cx: &mut Context<Self>) {
        let from = self.find_from().0;
        let words = self.find.words.read(cx).value().to_string();
        let Some(deck) = self.deck().cloned() else { return };
        let found = place::find(&deck, &words, self.find.case, self.find.whole);
        self.find.at = found.iter().position(|f| f.place() >= from).unwrap_or(0);
        (self.find.found, self.find.noted, self.find.of) = (found, false, Some(deck));
        *self.find.lit.borrow_mut() = None;
        if go {
            self.find_show(window, cx);
        }
        cx.notify();
    }

    /// While the find is out, a deck that has changed is looked through again as it is drawn.
    pub(super) fn find_sync(&mut self, cx: &mut Context<Self>) {
        let same = matches!((&self.find.of, self.deck()), (Some(a), Some(b)) if Arc::ptr_eq(a, b));
        if same || !self.find.open {
            return;
        }
        let Some(deck) = self.deck().cloned() else { return };
        let words = self.find.words.read(cx).value().to_string();
        let now = self.find.found.get(self.find.at).map(|f| f.place());
        let found = place::find(&deck, &words, self.find.case, self.find.whole);
        self.find.at = now.and_then(|now| found.iter().position(|f| f.place() >= now)).unwrap_or(0);
        self.find.noted &= found.get(self.find.at).map(|f| f.place()) == now;
        (self.find.found, self.find.of) = (found, Some(deck));
        *self.find.lit.borrow_mut() = None;
    }

    pub(super) fn find_step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let from = self.find_from();
        let same = matches!((&self.find.of, self.deck()), (Some(a), Some(b)) if Arc::ptr_eq(a, b));
        if !same {
            self.find_run(false, window, cx);
        }
        self.find.at = beside(&self.find.found, from, by);
        self.find_show(window, cx);
    }

    /// The place the find is on: its slide, with its words selected, brought where they are read (`sight::jump`). The keyboard stays in the field.
    fn find_show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.find.found.get(self.find.at).cloned() else { return };
        self.find.noted = f.shape.is_none();
        self.go_to_found(&f, window, cx);
    }

    /// The words of a place selected on its slide, or in its notes.
    pub(super) fn go_to_found(&mut self, f: &place::Found, window: &mut Window, cx: &mut Context<Self>) {
        let from = self.slide();
        if from != f.slide {
            self.run("slide.go", json!({"index": f.slide}), cx);
        }
        self.list_jump(from);
        match f.shape {
            Some(id) => {
                let group = self.state().and_then(|st| place::group_of(st, id)).map(|(g, _)| g);
                // SmartArt's words are PowerPoint's to change: the whole of it is chosen.
                if let Some(group) = group.filter(|g| self.smart(*g)) {
                    self.run("edit.select", json!({"ids": [group.0]}), cx);
                    self.place_in_view();
                    return cx.notify();
                }
                let mut params = json!({"id": id.0});
                if let Some((r, c)) = f.cell {
                    params["cell"] = json!([r, c]);
                }
                if self.state().is_some_and(|st| place::there(st, id)) && self.run("text.edit", params, cx) {
                    self.run("text.select", json!({"anchor": [f.from.0, f.from.1], "caret": [f.to.0, f.to.1]}), cx);
                    self.place_in_view();
                }
            }
            // The notes' own field has no mark of ours: its words are selected there.
            None => {
                self.run("edit.deselect", json!({}), cx);
                self.run("edit.deselect", json!({}), cx);
                more::bring_notes();
                self.sync_notes(window, cx);
                let range = bytes(&self.notes.read(cx).value(), f);
                self.notes.update(cx, |s, cx| s.set_selected_range(range, cx));
            }
        }
        cx.notify();
    }

    /// The places in the notes of the slide showing, as the field has them, and whether each is the one the find is on.
    pub(super) fn find_noted(&self, cx: &App) -> Vec<(std::ops::Range<usize>, bool)> {
        let (slide, text) = (self.slide(), self.notes.read(cx).value());
        self.find.found.iter().enumerate().filter(|(_, f)| f.slide == slide && f.shape.is_none()).map(|(n, f)| (bytes(&text, f), self.find.noted && n == self.find.at)).collect()
    }

    /// Whether a group of the slide showing is SmartArt.
    pub(super) fn smart(&self, id: ShapeId) -> bool {
        matches!((&self.kept, self.slide_now()), (Kept::File(b), Some(slide)) if b.smart.contains(&(slide.id, id)))
    }

    /// Whether a place found may be written in: SmartArt's may not.
    fn writes_at(&self, f: &place::Found) -> bool {
        let (Some(id), Some(deck), Kept::File(base)) = (f.shape, self.deck(), &self.kept) else { return true };
        let Some(slide) = deck.slides.get(f.slide) else { return false };
        !slide.shapes.iter().any(|s| base.smart.contains(&(slide.id, s.id)) && deckcraft_model::find_shape(std::slice::from_ref(s), id).is_some())
    }

    /// The words selected replaced, where they are one of the places, and the next gone to; or every place's, as one step to undo.
    fn replace(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.find_sync(cx);
        let with = self.find.with.read(cx).value().to_string();
        let here = self.find_from();
        let on = |f: &place::Found| f.place() == here.0 && f.to == here.1.3;
        let these: Vec<place::Found> = self.find.found.iter().filter(|f| (all || on(f)) && self.writes_at(f)).cloned().collect();
        if these.is_empty() {
            if !all {
                self.find_step(1, window, cx);
            }
            return;
        }
        self.as_one("Replace", |s| place::replace(s, &these, &with), cx);
        self.sync_notes(window, cx);
        if all {
            cx.emit(DeckEvent::Done(crate::i18n::count(these.len(), "{n} place changed.", "{n} places changed.")));
            return self.find_run(false, window, cx);
        }
        // On from the end of what was put in, which may have the words in it.
        let f = &these[0];
        let (slide, turn, cell, (line, at)) = f.place();
        let end = (slide, turn, cell, (line, at + with.chars().count()));
        self.find_run(false, window, cx);
        self.find.at = beside(&self.find.found, (end, end), 1);
        self.find_show(window, cx);
    }

    /// The places on the slide showing as they are marked, in the slide's points: under what is selected, as Word has them.
    pub(super) fn find_lit(&self) -> Rc<Vec<(usize, [At2; 4])>> {
        let (Some(st), Some(of), true) = (self.state(), &self.find.of, self.find.open) else { return Default::default() };
        let slide = self.slide();
        let mut kept = self.find.lit.borrow_mut();
        if let Some((.., rects)) = kept.as_ref().filter(|(deck, n, _)| Arc::ptr_eq(deck, of) && *n == slide) {
            return rects.clone();
        }
        let mut out = Vec::new();
        let mut last: Option<(ShapeId, Option<At>, (deckcraft_text::TextLayout, deckcraft_engine::geom::Affine))> = None;
        for (n, f) in self.find.found.iter().enumerate().filter(|(_, f)| f.slide == slide).take(MARKED) {
            let Some(id) = f.shape else { continue };
            if last.as_ref().is_none_or(|(a, cell, _)| (*a, *cell) != (id, f.cell)) {
                last = place::words(st, &TextSel { shape: id, cell: f.cell, ..Default::default() }).map(|w| (id, f.cell, w));
            }
            let Some((_, _, (layout, by))) = last.as_ref() else { continue };
            for r in layout.selection_rects(place::pos(f.from), place::pos(f.to)) {
                out.push((n, [(r.x0, r.y0), (r.x1, r.y0), (r.x1, r.y1), (r.x0, r.y1)].map(|(x, y)| *by * At2::new(x, y))));
            }
        }
        let rects = Rc::new(out);
        *kept = Some((of.clone(), slide, rects.clone()));
        rects
    }

    /// The place the find is on, while its words are what is selected: they wear its color and no selection's over it.
    pub(super) fn find_here(&self) -> Option<usize> {
        let f = self.find.found.get(self.find.at).filter(|f| self.find.open && f.slide == self.slide())?;
        let t = self.writing()?;
        (Some(t.shape) == f.shape && t.cell == f.cell && t.ordered() == (f.from, f.to)).then_some(self.find.at)
    }

    /// The find's card, over the slide at its top right, so nothing moves for it.
    pub(super) fn render_find(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let moving = self.motion.amount("deck-find", self.find.open, cx);
        let k = moving.unwrap_or(if self.find.open { 1. } else { 0. });
        // From the first frame of its coming, as its field has the keyboard.
        if k <= 0. && !self.find.open {
            return None;
        }
        let theme = cx.theme().clone();
        let empty = self.find.words.read(cx).value().is_empty();
        let n = self.find.found.len();
        let (field, apart) = crate::widgets::find_field(self.stage_room().0, 4, 2);
        let figure = if empty { String::new() } else if n == 0 { "0".into() } else { format!("{} / {n}", self.find.at + 1) };
        let b = |id: &'static str, icon: &'static str, words: &'static str, on: bool, live: bool| card_button(id, icon, t(words), on, live, &theme);
        let mut options = vec![b("deck-find-case", "icons/case-sensitive.svg", phrase("Match Case"), self.find.case, true).on_click(cx.listener(|this, _, window, cx| {
                this.find.case = !this.find.case;
                this.find_run(false, window, cx);
            })).into_any_element(), b("deck-find-whole", "icons/whole-word.svg", phrase("Whole Word"), self.find.whole, true).on_click(cx.listener(|this, _, window, cx| {
                this.find.whole = !this.find.whole;
                this.find_run(false, window, cx);
            })).into_any_element()];
        let top = h_flex()
            .gap(px(2.))
            .child(b("deck-find-more", if self.find.with_open { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" }, phrase("Replace"), false, true).on_click(cx.listener(|this, _, _, cx| {
                this.find.with_open = !this.find.with_open;
                cx.notify();
            })))
            .child(div().w(px(field)).child(Input::new(&self.find.words).small().focus_bordered(false).suffix(div().pl(px(6.)).text_size(px(11.)).text_color(theme.muted_foreground).child(figure))))
            .children(if apart { Vec::new() } else { std::mem::take(&mut options) })
            .child(b("deck-find-prev", "icons/chevron-up.svg", phrase("Previous (⇧⌘G)"), false, n > 0).on_click(cx.listener(|this, _, window, cx| this.find_step(-1, window, cx))))
            .child(b("deck-find-next", "icons/chevron-down.svg", phrase("Next (⌘G)"), false, n > 0).on_click(cx.listener(|this, _, window, cx| this.find_step(1, window, cx))))
            .child(b("deck-find-close", "icons/close.svg", phrase("Close"), false, true).on_click(cx.listener(|this, _, window, cx| this.find_close(window, cx))));
        let under = self.find.with_open.then(|| {
            h_flex()
                .gap(px(2.))
                .pl(px(26.))
                .child(div().w(px(field)).child(Input::new(&self.find.with).small().focus_bordered(false)))
                .child(b("deck-replace", "icons/replace.svg", phrase("Replace"), false, n > 0).on_click(cx.listener(|this, _, window, cx| this.replace(false, window, cx))))
                .child(b("deck-replace-all", "icons/replace-all.svg", phrase("Replace All"), false, n > 0).on_click(cx.listener(|this, _, window, cx| this.replace(true, window, cx))))
        });
        Some(
            find_card("deck-find", 10. - 5. * (1. - k), &theme)
                .opacity(k)
                // Enter is the field's, and no line of what is behind it.
                .on_key_down(|e: &KeyDownEvent, _, cx| {
                    if e.keystroke.key == "enter" {
                        cx.stop_propagation();
                    }
                })
                .on_action(|_: &gpui_component::input::Enter, _, _| {})
                .child(top)
                .children(crate::widgets::find_options(apart, 26., options))
                .children(under)
                .when(moving.is_some(), |d| d.child(crate::widgets::next_frame()))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::beside;
    use crate::deck::place::{find, replace, Found};
    use deckcraft_engine::Session;
    use serde_json::json;

    fn deck() -> Session {
        let mut s = Session::with_new();
        for body in ["one map, two maps", "no such thing", "map"] {
            s.execute("slide.new", &json!({"layout": "titleAndContent", "title": "T", "body": body})).unwrap();
        }
        s.execute("slide.notes", &json!({"text": "a map here"})).unwrap();
        s
    }

    #[test]
    fn the_next_place_is_from_what_is_selected_and_round_the_ends() {
        let s = deck();
        let all = find(&s.doc().unwrap().doc, "map", false, false);
        assert_eq!(all.iter().map(|f| f.slide).collect::<Vec<_>>(), [1, 1, 3, 3]);
        let on = |f: &Found| {
            let p = f.place();
            (p, (p.0, p.1, p.2, f.to))
        };
        assert_eq!((beside(&all, on(&all[0]), 1), beside(&all, on(&all[0]), -1), beside(&all, on(&all[3]), 1)), (1, 3, 0));
        // From a caret, and from the beginning of a slide with none.
        let top = |slide: usize| ((slide, 0, (0, 0), (0, 0)), (slide, 0, (0, 0), (0, 0)));
        assert_eq!((beside(&all, top(0), 1), beside(&all, top(2), 1), beside(&all, top(2), -1)), (0, 2, 1));
        let within = (all[0].place().0, all[0].place().1, (0, 0), (0, 6));
        assert_eq!((beside(&all, (within, within), 1), beside(&all, (within, within), -1)), (1, 0));
        assert_eq!(beside(&[], top(0), 1), 0);
    }

    #[test]
    fn words_are_found_whole_and_by_their_case() {
        let s = deck();
        let deck = &s.doc().unwrap().doc;
        assert_eq!(find(deck, "map", false, true).len(), 3);
        assert_eq!((find(deck, "Map", false, false).len(), find(deck, "Map", true, false).len()), (4, 0));
    }

    #[test]
    fn every_place_is_replaced_with_its_look_and_the_view_stays() {
        let mut s = deck();
        s.execute("slide.go", &json!({"index": 1})).unwrap();
        let id = s.doc().unwrap().shapes()[1].id.0;
        s.execute("text.edit", &json!({"id": id})).unwrap();
        s.execute("text.select", &json!({"anchor": [0, 4], "caret": [0, 7]})).unwrap();
        s.execute("format.bold", &json!({"on": true})).unwrap();
        s.execute("text.exit", &json!({})).unwrap();
        s.execute("slide.go", &json!({"index": 2})).unwrap();
        let all = find(&s.doc().unwrap().doc, "map", false, false);
        assert!(replace(&mut s, &all, "chart"));
        let st = s.doc().unwrap();
        assert_eq!(st.selection.slide, 2);
        let body = st.doc.slides[1].shapes[1].text.as_ref().unwrap();
        assert_eq!(body.text(), "one chart, two charts");
        let bold = |n: usize| deckcraft_model::edit::props_at(body, (0, n)).bold == Some(true);
        assert!(bold(5) && bold(9) && !bold(3) && !bold(11));
        assert_eq!((st.doc.slides[3].shapes[1].text.as_ref().unwrap().text(), st.doc.slides[3].notes.text()), ("chart".into(), "a chart here".into()));
    }
}
