//! The sections a deck's slides are in: their names in the list at the left, folded and unfolded there, and made, named, moved and taken away from there and from Home. Which slide is in which goes by the order of the slides (`of_slides`), as the file is written.

use gpui_component::{Icon, Sizable as _};

use super::*;
use crate::menu::Entry;
use crate::naming::{Naming, Over};
use crate::ribbon::{menu, Tool};
use crate::widgets::Lights as _;

/// How tall a section's name is in the list.
pub(super) const HEAD: f32 = 28.;

/// The deck before a section was made, and as it was `made`.
pub(super) struct Unmade {
    deck: Arc<Presentation>,
    selection: deckcraft_engine::Selection,
    history: deckcraft_engine::History,
    made: Arc<Presentation>,
}

/// Which section each slide is in, in the order of the deck; nothing where there are none.
pub(super) fn of_slides(deck: &Presentation) -> Vec<usize> {
    if deck.sections.is_empty() {
        return Vec::new();
    }
    let mut at = 0;
    deck.slides
        .iter()
        .map(|s| {
            at = deck.sections.iter().position(|x| x.slides.contains(&s.id)).filter(|k| *k >= at).unwrap_or(at);
            at
        })
        .collect()
}

/// Every slide written down in the section it stands in.
fn settle(deck: &mut Presentation) {
    let of = of_slides(deck);
    let mut lists = vec![Vec::new(); deck.sections.len()];
    for (n, s) in of.iter().zip(&deck.slides) {
        lists[*n].push(s.id);
    }
    for (section, slides) in deck.sections.iter_mut().zip(lists) {
        section.slides = slides;
    }
}

/// Where everything stands in the list: each section's name, each slide that is not folded away, and how tall it all is.
pub(super) struct Rows {
    pub heads: Vec<f32>,
    pub slides: Vec<Option<f32>>,
    pub tall: f32,
}

impl Rows {
    pub(super) fn of(deck: &Presentation, folded: &dyn Fn(usize) -> bool, (pad, row, gap): (f32, f32, f32)) -> Rows {
        let of = of_slides(deck);
        let mut y = pad;
        if of.is_empty() {
            let slides: Vec<Option<f32>> = (0..deck.slides.len()).map(|n| Some(pad + n as f32 * row)).collect();
            return Rows { heads: Vec::new(), tall: pad * 2. - gap + row * slides.len() as f32, slides };
        }
        let (mut heads, mut slides) = (Vec::new(), Vec::new());
        for s in 0..deck.sections.len() {
            heads.push(y);
            y += HEAD;
            for _ in of.iter().filter(|n| **n == s) {
                slides.push((!folded(s)).then_some(y));
                if !folded(s) {
                    y += row;
                }
            }
        }
        Rows { heads, slides, tall: y + pad - gap }
    }

    /// Before which slide something let go at a height would be, in which section, and where the line that says so stands.
    pub(super) fn gap(&self, deck: &Presentation, y: f32, row: f32, gap: f32) -> (usize, Option<usize>, f32) {
        let of = of_slides(deck);
        // Every place there is: over each slide, and under each section's last.
        let mut all: Vec<(usize, Option<usize>, f32)> = self.slides.iter().enumerate().filter_map(|(n, top)| Some((n, of.get(n).copied(), (*top)? - gap / 2.))).collect();
        match self.heads.is_empty() {
            true => all.push((self.slides.len(), None, self.slides.last().copied().flatten().map_or(0., |t| t + row - gap / 2.))),
            false => all.extend(self.heads.iter().enumerate().map(|(s, head)| {
                let last = of.iter().rposition(|x| *x == s);
                let under = last.and_then(|n| self.slides[n]).map_or(head + HEAD - gap / 2., |t| t + row - gap / 2.);
                (last.map_or_else(|| of.iter().take_while(|x| **x < s).count(), |n| n + 1), Some(s), under)
            })),
        }
        all.into_iter().min_by(|a, b| (a.2 - y).abs().total_cmp(&(b.2 - y).abs())).unwrap_or((0, None, 0.))
    }
}

impl DeckPane {
    /// The rows of the list, with what is folded away left out.
    pub(super) fn list_rows(&self, pad: f32, row: f32, gap: f32) -> Rows {
        match self.deck() {
            Some(deck) => Rows::of(deck, &|n| self.is_folded(n), (pad, row, gap)),
            None => Rows { heads: Vec::new(), slides: Vec::new(), tall: 0. },
        }
    }

    fn fold_key(&self, n: usize) -> Option<(String, Option<SlideId>)> {
        self.deck()?.sections.get(n).map(|s| (s.name.clone(), s.slides.first().copied()))
    }

    pub(super) fn is_folded(&self, n: usize) -> bool {
        !self.folded.is_empty() && self.fold_key(n).is_some_and(|k| self.folded.contains(&k))
    }

    pub(super) fn fold(&mut self, n: usize, to: bool, cx: &mut Context<Self>) {
        let Some(key) = self.fold_key(n) else { return };
        if to {
            self.folded.insert(key);
        } else {
            self.folded.remove(&key);
        }
        cx.notify();
    }

    /// The section of the slide showing is unfolded.
    pub(super) fn unfold_here(&mut self) {
        let Some(n) = self.deck().and_then(|d| of_slides(d).get(self.slide()).copied()) else { return };
        if let Some(key) = self.fold_key(n) {
            self.folded.remove(&key);
        }
    }

    pub(super) fn section_tool(&self) -> Tool<Self> {
        let here = self.deck().and_then(|d| of_slides(d).get(self.slide()).copied());
        menu("deck-section", "icons/layout-rows.svg", phrase("Section"), self.section_rows(here)).live(self.slide_now().is_some())
    }

    /// What there is to do with a section, by its place among them.
    fn section_rows(&self, n: Option<usize>) -> Vec<Entry> {
        let all = self.deck().map_or(0, |d| d.sections.len());
        let mut rows = vec![Entry::choice("section:add", "icons/plus.svg", t("Add Section"))];
        let Some(n) = n.filter(|n| *n < all) else { return rows };
        rows.extend([
            Entry::choice(format!("section:name:{n}"), "icons/pencil.svg", t("Rename Section")),
            Entry::Rule,
            Entry::choice(format!("section:gone:{n}"), "icons/ungroup.svg", t("Remove Section")),
            Entry::choice(format!("section:slides:{n}"), "icons/trash.svg", t("Remove Section & Slides")),
            Entry::choice("section:none", "icons/eraser.svg", t("Remove All Sections")),
            Entry::Rule,
        ]);
        if n > 0 {
            rows.push(Entry::choice(format!("section:up:{n}"), "icons/arrow-up.svg", t("Move Section Up")));
        }
        if n + 1 < all {
            rows.push(Entry::choice(format!("section:down:{n}"), "icons/arrow-down.svg", t("Move Section Down")));
        }
        if all > 1 {
            rows.push(Entry::Rule);
        }
        rows.extend([Entry::choice("section:fold", "icons/chevrons-down-up.svg", t("Collapse All")), Entry::choice("section:unfold", "icons/chevrons-up-down.svg", t("Expand All"))]);
        rows
    }

    /// One of those chosen. Whether it was one.
    pub(super) fn section_act(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(id) = id.strip_prefix("section:") else { return false };
        let (act, n) = id.split_once(':').map_or((id, 0), |(a, n)| (a, n.parse().unwrap_or(0)));
        let all = self.deck().map_or(0, |d| d.sections.len());
        match act {
            "add" => self.add_section(window, cx),
            "name" => self.name_section(n, window, cx),
            "gone" => self.section_run("section.remove", json!({ "index": n }), cx),
            "slides" => self.section_run("section.remove", json!({"index": n, "slides": true}), cx),
            "none" => self.section_run("section.removeAll", json!({}), cx),
            "up" => self.section_run("section.move", json!({"index": n, "to": n.saturating_sub(1)}), cx),
            "down" => self.section_run("section.move", json!({"index": n, "to": n + 1}), cx),
            "fold" | "unfold" => (0..all).for_each(|k| self.fold(k, act == "fold", cx)),
            _ => {}
        }
        true
    }

    /// A command of sections, once every slide is written down in its own.
    fn section_run(&mut self, id: &'static str, with: Value, cx: &mut Context<Self>) {
        self.as_one("Section", |s| {
            let _ = s.edit(|deck, _| {
                settle(deck);
                Ok(())
            });
            s.execute(id, &with).is_ok()
        }, cx);
    }

    /// A section from the first slide chosen on, its name written in its head
    /// as it is made: Escape there and none is (`section_named`).
    fn add_section(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was = self.session.doc().ok().map(|st| (st.doc.clone(), st.selection.clone(), st.history.clone()));
        // The slides before the first section made are in one of their own, named in the person's language.
        let (at, first) = (self.first_chosen(), self.deck().is_some_and(|d| d.sections.is_empty()));
        self.section_run("section.add", json!({"at": at, "name": t("Untitled Section")}), cx);
        if first && at > 0 {
            let _ = self.session.edit(|deck, _| {
                if let Some(s) = deck.sections.first_mut() {
                    s.name = t("Default Section").into();
                }
                Ok(())
            });
        }
        if let Some(n) = self.deck().and_then(|d| of_slides(d).get(at).copied()) {
            self.name_section(n, window, cx);
            self.part_new = was.zip(self.deck().cloned()).map(|((deck, selection, history), made)| Unmade { deck, selection, history, made });
        }
    }

    /// The section just made was not to be: the deck and its steps as they were.
    fn unmake_section(&mut self, new: Unmade, cx: &mut Context<Self>) {
        if let Some(st) = self.session.active_mut().filter(|st| Arc::ptr_eq(&st.doc, &new.made)) {
            (st.doc, st.selection, st.history) = (new.deck, new.selection, new.history);
        }
        self.after(cx);
    }

    /// A section's name written in its head, which is brought into sight.
    fn name_section(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.deck().and_then(|d| d.sections.get(n)).map(|s| s.name.clone()) else { return };
        if self.way != super::view::Way::Sorter && (self.outlined || !self.side_out()) {
            self.outlined = false;
            self.beside.turn(Beside::Pages);
            cx.notify();
        }
        self.head_in_view(n);
        self.part_named = Some(Naming::begin(n, &name, Self::section_named, window, cx));
        cx.notify();
    }

    fn section_named(&mut self, over: Over, window: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = self.part_named.take() else { return };
        let new = self.part_new.take();
        let (name, n) = (naming.typed(cx).trim().to_string(), naming.of);
        let had = self.deck().and_then(|d| d.sections.get(n)).map(|s| s.name.clone());
        if over != Over::Undone && !name.is_empty() && had.is_some_and(|had| had != name) {
            let was = self.is_folded(n);
            self.section_run("section.rename", json!({"index": n, "name": name}), cx);
            // Made and named are one step.
            if let Some(st) = self.session.active_mut().filter(|_| new.is_some()) {
                st.history.undo.pop();
            }
            self.fold(n, was, cx);
        }
        if let Some(new) = new.filter(|_| over == Over::Undone) {
            self.unmake_section(new, cx);
        }
        if over != Over::Left {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// The first of the slides chosen.
    fn first_chosen(&self) -> usize {
        self.state().and_then(|st| st.doc.slides.iter().position(|s| st.selection.slides.contains(&s.id))).unwrap_or(self.slide())
    }

    /// Slides just moved are in the section they were let go in.
    pub(super) fn moved_into(&mut self, slides: &[SlideId], section: Option<usize>) {
        let Some(section) = section else { return };
        if let Some(st) = self.session.active_mut() {
            let deck = Arc::make_mut(&mut st.doc);
            for s in &mut deck.sections {
                s.slides.retain(|id| !slides.contains(id));
            }
            if let Some(s) = deck.sections.get_mut(section) {
                s.slides.extend(slides);
            }
            let order: Vec<SlideId> = deck.slides.iter().map(|s| s.id).collect();
            for s in &mut deck.sections {
                s.slides.sort_by_key(|id| order.iter().position(|o| o == id));
            }
        }
    }

    /// A section's name in the list: a press folds it.
    pub(super) fn section_head(&self, n: usize, top: f32, wide: f32, theme: &gpui_component::Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(deck) = self.deck() else { return div().into_any_element() };
        let (folded, count) = (self.is_folded(n), of_slides(deck).iter().filter(|s| **s == n).count());
        let name = deck.sections[n].name.clone();
        div()
            .id(("deck-section-head", n))
            .absolute()
            .top(px(top))
            .left(px(5.))
            .w(px(wide - 12.))
            .h(px(HEAD - 4.))
            .px(px(5.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .gap(px(4.))
            .cursor_pointer()
            .lights(format!("deck-section-{n}"), theme.foreground.opacity(0.07))
            .text_size(px(11.5))
            .child(Icon::default().path(if folded { "icons/chevron-right.svg" } else { "icons/chevron-down.svg" }).with_size(px(12.)).text_color(theme.muted_foreground))
            .child(match self.part_named.as_ref().filter(|p| p.of == n) {
                Some(naming) => div().flex_1().min_w_0().flex().font_weight(FontWeight::MEDIUM).child(naming.draw(false, Self::section_named, cx)),
                None => div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(name),
            })
            .child(div().flex_shrink_0().text_color(theme.muted_foreground).child(count.to_string()))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                this.close_picker(window, cx);
                this.fold(n, !this.is_folded(n), cx);
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let rows = this.section_rows(Some(n)).into_iter().skip(1).collect();
                this.menus.show("deck-section", e.position, rows);
                cx.notify();
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui has a `test` of its own.
    use core::prelude::v1::test;

    #[test]
    fn slides_stand_under_the_names_of_their_sections() {
        let mut s = Session::with_new();
        for _ in 0..4 {
            s.execute("slide.new", &json!({})).unwrap();
        }
        let rows = |s: &Session, folded: usize| Rows::of(&s.doc().unwrap().doc, &|n| n == folded, (10., 50., 10.));
        assert_eq!(rows(&s, 9).slides[4], Some(210.));
        s.execute("section.add", &json!({"name": "b", "at": 2})).unwrap();
        s.execute("section.add", &json!({"name": "c", "at": 4})).unwrap();
        let deck = s.doc().unwrap().doc.clone();
        assert_eq!(of_slides(&deck), [0, 0, 1, 1, 2]);
        let all = rows(&s, 9);
        assert_eq!(all.heads, [10., 138., 266.]);
        assert_eq!(all.slides, [Some(38.), Some(88.), Some(166.), Some(216.), Some(294.)]);
        let one = rows(&s, 1);
        assert_eq!((one.heads[2], one.slides[2], one.slides[4]), (166., None, Some(194.)));
        // Between two sections there are two places: the end of one and the beginning of the next.
        assert_eq!((all.gap(&deck, 134., 50., 10.).0, all.gap(&deck, 134., 50., 10.).1), (2, Some(0)));
        assert_eq!((all.gap(&deck, 160., 50., 10.).0, all.gap(&deck, 160., 50., 10.).1), (2, Some(1)));
        assert_eq!(all.gap(&deck, 900., 50., 10.).0, 5);
    }

    #[test]
    fn a_slide_no_section_names_is_in_the_one_it_stands_in() {
        let mut s = Session::with_new();
        s.execute("slide.new", &json!({})).unwrap();
        s.execute("section.add", &json!({"name": "b", "at": 1})).unwrap();
        let mut deck = (*s.doc().unwrap().doc).clone();
        deck.sections.iter_mut().for_each(|x| x.slides.retain(|id| *id != deck.slides[1].id));
        assert_eq!(of_slides(&deck), [0, 0]);
        settle(&mut deck);
        assert_eq!(deck.sections[0].slides.len(), 2);
    }
}
