//! The tools' row over the sheet: at its left end what puts the panel beside
//! the file out and away, saves and undoes, over the page the tools, and at
//! its right the pages' place and zoom and the two ways the file is seen.
//! Each is there for the kinds of file that have it. The tools are drawn by
//! `ribbon.rs` in every kind: in pages with names for Word, Excel and
//! PowerPoint, in one for the rest.

use crate::office_ui::{Place, Zoom};
use super::*;
use crate::widgets::mix;
use crate::ribbon::{self, Dress, Ribbon};
use crate::pane::{shows_two_ways, ToolSet};

/// Between the place and zoom at the row's right end and what is after it.
const VIEW_GAP: f32 = 16.;
/// The way a file is seen, two segments at the row's right end.
const EYE_W: f32 = 26.;
const EYE_H: f32 = 22.;
const EYE_PAD: f32 = 3.;
const WAYS_W: f32 = (EYE_W + EYE_PAD) * 2.;
/// Between two buttons.
const TOOL_GAP: f32 = 2.;

/// What gives way in a row of pages as the room goes, in order: the count
/// of words, the room round the pages, the zoom's two buttons, the pages'
/// place in the middle, their names one at a time, all but the one showing,
/// which page of the file it is, that one's name, and the zoom.
const GIVING: [(Place, Zoom, Dress, bool); 9] = [
    (Place::Counted, Zoom::Full, Dress::Roomy, true),
    (Place::Said, Zoom::Full, Dress::Roomy, true),
    (Place::Said, Zoom::Full, Dress::Tight, true),
    (Place::Said, Zoom::Said, Dress::Tight, true),
    (Place::Said, Zoom::Said, Dress::Icons, false),
    (Place::Said, Zoom::Said, Dress::One, false),
    (Place::Left, Zoom::Said, Dress::One, false),
    (Place::Left, Zoom::Said, Dress::Mark, false),
    (Place::Left, Zoom::Gone, Dress::Mark, false),
];

impl Viewer {
    /// Whether the file showing has a row: any tools, a panel beside it or
    /// two ways to be seen. One still being read keeps the row's room, so
    /// its sheet stands where it will.
    fn has_row(&self, cx: &App) -> bool {
        let Some(pane) = self.pane.clone() else { return false };
        let p = pane.read(cx);
        let Some(v) = p.view.as_ref() else { return false };
        match &v.body {
            FileBody::Reading | FileBody::Notebook(_) => true,
            _ => p.tool_set() != ToolSet::None || shows_two_ways(v) || self.beside(cx).is_some(),
        }
    }

    /// Whether the file's tools are in pages: a row of their names, and one
    /// of the tools. One still being read is known by its name.
    fn paged(&self, cx: &App) -> bool {
        let Some(pane) = self.pane.clone() else { return false };
        let p = pane.read(cx);
        let Some(v) = p.view.as_ref() else { return false };
        match &v.body {
            FileBody::Word | FileBody::Deck => true,
            FileBody::Grid(_) => p.grid().is_some_and(|g| g.read(cx).data.book().is_some()),
            FileBody::Reading => {
                let ext = v.path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                crate::word::opens(&ext).is_some() || crate::deck::opens(&ext).is_some() || crate::sheet::data::is_book(&ext)
            }
            _ => false,
        }
    }

    /// How tall what stands over the sheet is.
    pub fn tools_h(&self, cx: &App) -> f32 {
        match (self.has_row(cx), self.paged(cx)) {
            (false, _) => 0.,
            (_, true) => ribbon::NAMES_H + self.stood(cx),
            _ => self.stood(cx),
        }
    }

    /// How tall the rows of tools stand, as they were just drawn.
    fn stood(&self, cx: &App) -> f32 {
        let Some(pane) = self.pane.clone() else { return ribbon::FIRST_H };
        let p = pane.read(cx);
        if let Some(word) = p.word_here() {
            return word.read(cx).kept().stood();
        }
        if let Some(deck) = p.deck() {
            return deck.read(cx).kept().stood();
        }
        p.grid().map_or_else(|| p.kept().stood(), |g| g.read(cx).kept().stood())
    }

    /// The rows of a file whose tools are in pages: at the left what
    /// puts the panel out, saves and undoes, the pages' names in the
    /// middle, the place and the zoom at the right, and under them the
    /// tools of the page showing, in the middle too.
    fn render_pages<V: Ribbon>(&self, of: &Entity<V>, dirty: bool, whole: f32, id: &'static str, wide: impl Fn(&V, Place, f32, &App) -> f32, view: impl FnOnce(&mut V, Place, f32, &mut Context<V>) -> AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let beside = self.render_beside(cx);
        let save = self.save_button(dirty, cx);
        let step = crate::office_ui::STEP;
        let left = if beside.is_some() { step + crate::office_ui::HAIRLINE } else { 0. } + step + ribbon::history_w(of.read(cx));
        let fits = |&(place, zoom, dress, middle): &(Place, Zoom, Dress, bool)| ribbon::fits(of.read(cx), whole, (left, wide(of.read(cx), place, zoom.share(), cx)), dress, middle, cx);
        let (place, zoom, dress, _) = GIVING.into_iter().find(fits).unwrap_or(GIVING[8]);
        let share = crate::office_ui::zoom_share(id, zoom);
        let (right, least, aside) = (wide(of.read(cx), place, share, cx), wide(of.read(cx), place.min(Place::Said), 0., cx), self.aside);
        let (history, names, tools, view) = of.update(cx, |v, cx| (ribbon::history(v, cx), ribbon::names(v, whole, aside, (left, right), least, dress, cx), ribbon::tools(v, whole, aside, cx), view(v, place, share, cx)));
        let ends = h_flex().gap(px(TOOL_GAP)).when_some(beside, |d, b| d.child(b).child(crate::office_ui::divider(&theme))).child(save).child(history);
        v_flex()
            .w_full()
            .flex_shrink_0()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(h_flex().relative().w_full().h(px(ribbon::NAMES_H)).px(px(SHEET_MARGIN)).justify_between().items_center().border_b_1().border_color(theme.border).child(ends).child(view).child(div().absolute().top_0().left(px(SHEET_MARGIN)).h_full().child(names)))
            .child(div().w_full().px(px(SHEET_MARGIN)).child(tools))
            .into_any_element()
    }

    /// The row, for a file that has one.
    pub(super) fn render_tools(&self, whole: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.has_row(cx) {
            return None;
        }
        if let Some(word) = self.pane.clone().and_then(|p| p.read(cx).word_here()) {
            let dirty = word.read(cx).dirty();
            return Some(self.render_pages(&word, dirty, whole, "word-zoom-out", |w, place, share, cx| w.view_wide(place, share, cx), |w, place, share, cx| w.view_strip(place, share, cx), cx));
        }
        if let Some(deck) = self.pane.clone().and_then(|p| p.read(cx).deck().cloned()) {
            let dirty = deck.read(cx).dirty();
            return Some(self.render_pages(&deck, dirty, whole, "deck-zoom-out", |d, place, share, cx| d.view_wide(place, share, cx), |d, place, share, cx| d.view_strip(place, share, cx), cx));
        }
        let sheet = self.pane.clone().and_then(|p| p.read(cx).grid().cloned());
        if let Some(book) = sheet.as_ref().filter(|s| s.read(cx).data.book().is_some()) {
            let dirty = book.read(cx).dirty(cx);
            return Some(self.render_pages(book, dirty, whole, "sheet-zoom-out", |s, _, share, cx| s.view_wide(share, cx), |s, _, share, cx| s.view_strip(share, cx), cx));
        }
        // Every other kind has one page of tools: a row of them between what
        // stands at its ends.
        let pane = self.pane.clone()?;
        pane.update(cx, |p, cx| p.bar_sync(cx));
        let step = crate::office_ui::STEP;
        let (mut left, mut left_w, mut right, mut right_w) = (h_flex().gap(px(TOOL_GAP)), 0., h_flex(), 0.);
        if let Some(beside) = self.render_beside(cx) {
            (left, left_w) = (left.child(beside), step);
        }
        let (dirty, writes) = match &sheet {
            Some(sheet) => (sheet.read(cx).dirty(cx), true),
            None => (pane.read(cx).bar_dirty(), pane.read(cx).bar_writes()),
        };
        if writes {
            if left_w > 0. {
                (left, left_w) = (left.child(crate::office_ui::divider(cx.theme())), left_w + crate::office_ui::HAIRLINE);
            }
            let (history, wide) = match &sheet {
                Some(sheet) => sheet.update(cx, |s, cx| (ribbon::history(s, cx), ribbon::history_w(s))),
                None => pane.update(cx, |p, cx| (ribbon::history(p, cx), ribbon::history_w(p))),
            };
            left = left.child(self.save_button(dirty, cx)).child(history);
            left_w += step + wide;
        }
        let reader = pane.read(cx).reader.clone();
        let ways = self.render_ways(cx);
        let size = pane.read(cx).bar_page();
        // Short of room the names beside the icons go first, then the zoom's
        // two buttons, then tools. The room the buttons leave (`spare`)
        // brings no name back: a window drawn in never does.
        let zooms = if sheet.is_some() { Some("sheet-zoom-out") } else if reader.is_some() { Some("pdf-out") } else { size.map(|_| "page-out") };
        let after = 8. + if ways.is_some() { VIEW_GAP + WAYS_W } else { 0. };
        let share = zooms.map_or(1., |id| {
            let wide = |share: f32| match (&sheet, &reader) {
                (Some(sheet), _) => sheet.read(cx).view_wide(share, cx) + after,
                (_, Some(reader)) => reader.read(cx).view_wide(share, cx) + after,
                _ => crate::office_ui::zoom_w(share, cx) + after,
            };
            let full = match &sheet {
                Some(sheet) => ribbon::icons_fit(sheet.read(cx), whole, (left_w, wide(1.)), cx),
                _ => ribbon::icons_fit(pane.read(cx), whole, (left_w, wide(1.)), cx),
            };
            // With no room for so much as the tools' menu it goes too.
            let zoom = if full { Zoom::Full } else if left_w + step + 2. * TOOL_GAP + wide(0.) <= whole { Zoom::Said } else { Zoom::Gone };
            crate::office_ui::zoom_share(id, zoom)
        });
        let spare = crate::office_ui::zoom_w(1., cx) - crate::office_ui::zoom_w(share, cx);
        let view = match (&sheet, reader, size) {
            (Some(sheet), ..) => Some(sheet.update(cx, |s, cx| (s.view_strip(share, cx), s.view_wide(share, cx)))),
            (_, Some(reader), _) => Some(reader.update(cx, |r, cx| (r.view_strip(share, cx), r.view_wide(share, cx)))),
            (_, _, Some(size)) => Some((self.render_page_size(size, share, cx), crate::office_ui::zoom_w(share, cx))),
            _ => None,
        };
        if let Some((view, wide)) = view {
            (right, right_w) = (right.child(view), wide);
            if ways.is_some() {
                (right, right_w) = (right.child(div().w(px(VIEW_GAP))), right_w + VIEW_GAP);
            }
        }
        if let Some(ways) = ways {
            (right, right_w) = (right.child(ways), right_w + WAYS_W);
        }
        // Between the last tool and them, for the button to the other rows.
        let ends = ((left.into_any_element(), left_w), (div().pl(px(8.)).child(right).into_any_element(), right_w + 8.));
        let aside = self.aside;
        let row = match &sheet {
            Some(sheet) => sheet.update(cx, |s, cx| ribbon::bar(s, whole, aside, ends.0, ends.1, spare, cx)),
            None => pane.update(cx, |p, cx| ribbon::bar(p, whole, aside, ends.0, ends.1, spare, cx)),
        };
        // Off the tools it is the page's margin: a press there leaves the
        // keyboard where it is.
        Some(div().w_full().flex_shrink_0().px(px(SHEET_MARGIN)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(row).into_any_element())
    }

    /// How large a page of HTML is: the same control as every file's.
    fn render_page_size(&self, size: f32, share: f32, cx: &mut Context<Self>) -> AnyElement {
        let Some(pane) = self.pane.clone() else { return div().into_any_element() };
        let anchors = pane.read(cx).anchors.clone();
        let [out, how, closer] = crate::office_ui::zoom_parts(["page-out", "page-size", "page-in"], (crate::size::Fit::At(size), size, ""), true, &anchors, cx);
        let does = |act: fn(&mut Pane, &mut Context<Pane>)| {
            let pane = pane.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                swallow_click(window, cx);
                pane.update(cx, |p, cx| {
                    act(p, cx);
                    cx.notify();
                });
            }
        };
        let how = how.on_click(does(|p, cx| p.drop_page_sizes(cx))).into_any_element();
        let parts = vec![out.on_click(does(|p, _| p.page_zoom_step(Some(false)))).into_any_element(), how, closer.on_click(does(|p, _| p.page_zoom_step(Some(true)))).into_any_element()];
        crate::office_ui::view_row(parts, share).into_any_element()
    }

    /// The panel beside the file out or away: lit while it is out, pale
    /// until the file is read.
    fn render_beside(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (live, out) = match self.beside(cx)? {
            BesideOf::Pdf(reader) => (reader.is_some(), reader.is_some_and(|r| r.read(cx).side_out())),
            BesideOf::Word(word) => (word.is_some(), word.is_some_and(|w| w.read(cx).side_out())),
            BesideOf::Deck(deck) => (deck.is_some(), deck.is_some_and(|d| d.read(cx).side_out())),
            BesideOf::Text => (true, self.heads.is_out()),
        };
        let words = crate::shortcuts::keyed(t("Navigation"), "contents");
        Some(
            self.tool_cell("tool-beside", "icons/panel-left.svg", words.into(), out, live, cx)
                .when(live, |d| {
                    d.on_click(cx.listener(|this, _, window, cx| {
                        swallow_click(window, cx);
                        this.toggle_contents(cx);
                    }))
                })
                .into_any_element(),
        )
    }

    /// As it reads, or as it is written: an eye and a page of code, the one
    /// showing on a plate that slides between them, for a file seen both
    /// ways.
    fn render_ways(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pane = self.pane.clone()?;
        let raw = {
            let p = pane.read(cx);
            p.view.as_ref().filter(|v| shows_two_ways(v))?;
            p.raw
        };
        let theme = cx.theme().clone();
        // Each file's own: another file's tab shown slides nothing.
        let sliding = self.motion.amount(&format!("ways-{}", pane.entity_id()), raw, cx);
        let at = sliding.unwrap_or(if raw { 1. } else { 0. });
        let (track, plate) = if theme.mode.is_dark() { (theme.tab_bar_segmented, theme.secondary_active) } else { (theme.muted, theme.popover) };
        let segment = |id: &'static str, icon: &'static str, words: &'static str, to_raw: bool| {
            let words = crate::shortcuts::keyed(words, "raw");
            // The one come to moves; the one left does not.
            let here = raw == to_raw;
            let turning = crate::widgets::turned(id, icon, here);
            let icon = if here { turning } else { icon.into() };
            div()
                .id(id)
                .w(px(EYE_W))
                .h(px(EYE_H))
                .flex()
                .items_center()
                .justify_center()
                .text_color(mix(theme.muted_foreground, theme.foreground, crate::widgets::lit(id).max(if to_raw { at } else { 1. - at })))
                .cursor_pointer()
                .child(crate::widgets::hover_layer(id))
                .managed_tooltip(move |window, cx| tip(words.clone(), window, cx))
                .on_click(cx.listener(move |this, _, window, cx| {
                    swallow_click(window, cx);
                    if let Some(pane) = this.pane.clone().filter(|p| p.read(cx).raw != to_raw) {
                        pane.update(cx, |p, cx| p.toggle_raw(cx));
                    }
                    cx.notify();
                }))
                .child(Icon::default().path(icon).with_size(px(14.5)))
        };
        Some(
            h_flex()
                .id("ways")
                .relative()
                .flex_shrink_0()
                .p(px(EYE_PAD))
                .rounded(px(8.))
                .bg(track)
                .child(div().absolute().top(px(EYE_PAD)).left(px(EYE_PAD + EYE_W * at)).w(px(EYE_W)).h(px(EYE_H)).rounded(px(6.)).bg(plate).shadow_sm())
                .child(segment("way-read", "icons/eye.svg", t("Rendered"), false))
                .child(segment("way-raw", "icons/file-code.svg", t("Raw"), true))
                .when(sliding.is_some(), |d| d.child(crate::widgets::next_frame()))
                .into_any_element(),
        )
    }

    /// What is in the file written to it, pale while there is nothing new.
    fn save_button(&self, dirty: bool, cx: &mut Context<Self>) -> AnyElement {
        self.tool_cell("tool-save", "icons/device-floppy.svg", format!("{} (⌘S)", t("Save")).into(), false, dirty, cx)
            .when(dirty, |d| {
                d.on_click(cx.listener(|this, _, window, cx| {
                    swallow_click(window, cx);
                    this.save(window, cx);
                }))
            })
            .into_any_element()
    }

    fn tool_cell(&self, id: &'static str, icon: &'static str, words: SharedString, lit: bool, takes: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        crate::office_ui::strip_button(id, icon, words, if lit { crate::office_ui::Lit::On } else { crate::office_ui::Lit::Off }, takes, cx.theme())
    }
}
