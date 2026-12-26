//! The tools' row over the sheet: at its left end what puts the panel beside
//! the file out and away, saves and undoes, over the page the tools, and at
//! its right the pages' place and zoom and the two ways the file is seen.
//! Each is there for the kinds of file that have it, and none that a product
//! has in a head of its own (`Acts::Apart`). The tools are drawn by
//! `ribbon.rs` in every kind: in pages with names for Word, Excel and
//! PowerPoint, in one for the rest.

use crate::office_ui::Zoom;
use super::acts::ways_w;
use super::*;
use crate::ribbon::{self, Dress, Ribbon};
use crate::widgets::Lights as _;
use crate::pane::{shows_two_ways, ToolSet};

/// Between the place and zoom at the row's right end and what is after it.
const VIEW_GAP: f32 = 16.;
/// Between how a text is written and what is after it.
const WRITTEN_GAP: f32 = 8.;
/// Between two buttons.
const TOOL_GAP: f32 = 2.;

/// What gives way in a row of pages as the room goes, in order. What the
/// file is worked on with is there the longest: the count of words goes first,
/// then the room round the pages, the zoom's two buttons, the pages' place in
/// the middle, and the place and the zoom are one control before any page
/// loses its name. Those go one at a time, but never the one of the page
/// showing.
const GIVING: [(bool, Zoom, Dress, bool); 9] = [
    (true, Zoom::Full, Dress::Roomy, true),
    (false, Zoom::Full, Dress::Roomy, true),
    (false, Zoom::Full, Dress::Tight, true),
    (false, Zoom::Said, Dress::Tight, true),
    (false, Zoom::Said, Dress::Tight, false),
    (false, Zoom::One, Dress::Tight, false),
    (false, Zoom::One, Dress::Icons, false),
    (false, Zoom::One, Dress::One, false),
    (false, Zoom::One, Dress::Mark, false),
];

/// Whether two ends as wide as this leave the middle too little of a row. Tools
/// have two thirds of it at least; the names of pages a little less.
fn ends_fold(ends: f32, whole: f32, pages: bool) -> bool {
    ends > whole * if pages { 0.4 } else { 1. / 3. }
}

/// Whether the tools of a text of words are the product's to draw.
fn drawn_by_product() -> bool {
    crate::host().is_some_and(|h| h.draws_tools())
}

impl Viewer {
    /// Whether the file showing has a row: any tools, a panel beside it or
    /// two ways to be seen, those that stand in the row. One still being read
    /// keeps the row's room, so its sheet stands where it will.
    pub(super) fn has_row(&self, cx: &App) -> bool {
        let Some(pane) = self.pane.clone() else { return false };
        let p = pane.read(cx);
        let Some(v) = p.view.as_ref() else { return false };
        match &v.body {
            // Only looked at: what goes through its pages and makes them larger.
            FileBody::Pdf | FileBody::Picture(..) if p.looks() => true,
            _ if p.looks() => false,
            FileBody::Reading => !(drawn_by_product() && file_core::files::lang_for_path(&v.path.to_string_lossy()) == "markdown"),
            // A document seen by itself (Word's Focus) has nothing over it.
            FileBody::Word if p.word.as_ref().is_some_and(|w| w.read(cx).is_alone()) => false,
            // From its first frame, before its editor is made: a row that was there
            // for that one frame was room the words went without.
            FileBody::Markdown(_) if drawn_by_product() => false,
            _ if p.tool_set() != ToolSet::None => true,
            // Read and not written in: how large a page of HTML is, and what
            // its page of tools has (`Bar::Read`).
            FileBody::Html(_) => true,
            _ if crate::host::acts_apart() => shows_two_ways(v) || (self.beside(cx).is_some() && !crate::panel::is_apart()),
            // Any file can be exported, and its button is in the row.
            _ => self.exports(cx) || shows_two_ways(v) || self.beside(cx).is_some(),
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

    /// How tall what stands over the sheet is, and whether it is on its way: a
    /// file with tools the one way and none the other has them slide in. A
    /// product hangs a notice under it.
    pub fn tools_h(&self, cx: &App) -> (f32, bool) {
        let Some(pane) = &self.pane else { return (0., false) };
        let there = crate::widgets::chosen(&format!("tools-row-{}", pane.entity_id()), self.has_row(cx));
        ((self.tools_whole(cx) * there).round(), there > 0. && there < 1.)
    }

    fn tools_whole(&self, cx: &App) -> f32 {
        match self.paged(cx) {
            true => ribbon::names_h() + self.stood(cx),
            _ => self.stood(cx),
        }
    }

    /// How tall the rows of tools stand, as they were just drawn.
    fn stood(&self, cx: &App) -> f32 {
        let Some(pane) = self.pane.clone() else { return ribbon::first_h() };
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
    fn render_pages<V: Ribbon>(&self, of: &Entity<V>, dirty: bool, whole: f32, id: &'static str, wide: impl Fn(&V, bool, f32, &App) -> f32, view: impl FnOnce(&mut V, bool, f32, &mut Context<V>) -> AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let beside = self.render_beside(cx);
        let apart = crate::host::acts_apart();
        let step = crate::office_ui::step();
        let first = if beside.is_some() { step + crate::office_ui::hairline_w() } else { 0. };
        let folded = ends_fold(first + step * 4. + wide(of.read(cx), false, Zoom::One.share(), cx), whole, true);
        let (file, file_w) = (!apart).then(|| self.file_ends(dirty, folded, cx)).unzip();
        let left = first + file_w.unwrap_or(0.);
        let fits = |&(counted, zoom, dress, middle): &(bool, Zoom, Dress, bool)| ribbon::fits(of.read(cx), whole, (left, wide(of.read(cx), counted, zoom.share(), cx)), dress, middle, cx);
        let (counted, zoom, dress, _) = GIVING.into_iter().find(fits).unwrap_or(GIVING[8]);
        let share = crate::office_ui::zoom_share(id, zoom);
        let (right, aside) = (wide(of.read(cx), counted, share, cx), self.aside);
        let (names, tools, view) = of.update(cx, |v, cx| (ribbon::names(v, whole, aside, (left, right), dress, cx), ribbon::tools(v, whole, aside, cx), view(v, counted, share, cx)));
        let ends = h_flex().gap(px(TOOL_GAP)).when_some(beside, |d, b| d.child(b).when(!apart, |d| d.child(crate::office_ui::divider(&theme)))).children(file);
        v_flex()
            .w_full()
            .flex_shrink_0()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(h_flex().relative().w_full().h(px(ribbon::names_h())).px(px(SHEET_MARGIN)).justify_between().items_center().border_b_1().border_color(theme.border).child(ends).child(view).child(div().absolute().top_0().left(px(SHEET_MARGIN)).h_full().child(names)))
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
            return Some(self.render_pages(&word, dirty, whole, "word-zoom-out", |w, counted, share, cx| w.view_wide(counted, share, cx), |w, counted, share, cx| w.view_strip(counted, share, cx), cx));
        }
        if let Some(deck) = self.pane.clone().and_then(|p| p.read(cx).deck().cloned()) {
            let dirty = deck.read(cx).dirty();
            return Some(self.render_pages(&deck, dirty, whole, "deck-zoom-out", |d, _, share, cx| d.view_wide(share, cx), |d, _, share, cx| d.view_strip(share, cx), cx));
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
        let step = crate::office_ui::step();
        let (mut left, mut left_w, mut right, mut right_w) = (h_flex().gap(px(TOOL_GAP)), 0., h_flex(), 0.);
        if let Some(beside) = self.render_beside(cx) {
            (left, left_w) = (left.child(beside), step);
        }
        let looked = pane.read(cx).looks();
        let apart = crate::host::acts_apart() || looked;
        if !apart && self.written(cx).is_some() {
            let dirty = self.is_dirty(cx);
            if left_w > 0. {
                (left, left_w) = (left.child(crate::office_ui::divider(cx.theme())), left_w + crate::office_ui::hairline_w());
            }
            let right = if self.ways_switch(cx).is_some() { ways_w() } else { step * 2. };
            let (file, wide) = self.file_ends(dirty, ends_fold(left_w + step * 4. + right, whole, false), cx);
            left = left.child(file);
            left_w += wide;
            if let Some((mark, wide)) = pane.update(cx, |p, cx| p.mark_up(whole, cx)) {
                left = left.child(crate::office_ui::divider(cx.theme())).child(mark);
                left_w += crate::office_ui::hairline_w() + wide;
            }
        } else if !apart {
            if left_w > 0. {
                (left, left_w) = (left.child(crate::office_ui::divider(cx.theme())), left_w + crate::office_ui::hairline_w());
            }
            (left, left_w) = (left.child(self.export_button(cx)), left_w + step);
        }
        let reader = pane.read(cx).reader.clone();
        let ways = if apart { None } else { self.ways_switch(cx) };
        let size = pane.read(cx).bar_page();
        // The place and the zoom are less than any tool's name: they give way
        // before it, and are one control while the tools have not all they
        // have.
        let zooms = if sheet.is_some() { Some("sheet-zoom-out") } else if reader.is_some() { Some("pdf-out") } else { size.map(|_| "page-out") };
        let after = 8. + if ways.is_some() { VIEW_GAP + ways_w() } else { 0. };
        let share = zooms.map_or(1., |id| {
            let wide = |share: f32| match (&sheet, &reader) {
                (Some(sheet), _) => sheet.read(cx).view_wide(share, cx) + after,
                (_, Some(reader)) => reader.read(cx).view_wide(share, cx) + after,
                _ => crate::office_ui::zoom_w(share, cx) + after,
            };
            let fits = |zoom: Zoom| match &sheet {
                Some(sheet) => ribbon::all_said(sheet.read(cx), whole, (left_w, wide(zoom.share())), cx),
                _ => ribbon::all_said(pane.read(cx), whole, (left_w, wide(zoom.share())), cx),
            };
            let zoom = if fits(Zoom::Full) { Zoom::Full } else if size.is_some() || fits(Zoom::Said) { Zoom::Said } else { Zoom::One };
            crate::office_ui::zoom_share(id, zoom)
        });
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
            (right, right_w) = (right.child(ways), right_w + ways_w());
        }
        // How a text is written stands at the right end, its words giving way to
        // an icon before any tool does.
        if let Some((said, wide)) = self.written_said(cx) {
            let after = right_w + if right_w > 0. { WRITTEN_GAP } else { 0. } + 8.;
            let roomy = ribbon::all_said(pane.read(cx), whole, (left_w, wide + after), cx);
            let share = crate::widgets::chosen("written-words", roomy);
            let wide = step - TOOL_GAP + (wide - step + TOOL_GAP) * share;
            let button = self.render_written(&pane, said, wide, share, cx);
            let gap = if right_w > 0. { WRITTEN_GAP } else { 0. };
            (right, right_w) = (h_flex().child(button).child(div().w(px(gap))).child(right), right_w + gap + wide);
        }
        // Between the last tool and them, for the button to the other rows.
        let ends = ((left.into_any_element(), left_w), (div().pl(px(8.)).child(right).into_any_element(), if right_w > 0. { right_w + 8. } else { 0. }));
        let aside = self.aside;
        let row = match &sheet {
            Some(sheet) => sheet.update(cx, |s, cx| ribbon::bar(s, whole, aside, ends.0, ends.1, cx)),
            None => pane.update(cx, |p, cx| ribbon::bar(p, whole, aside, ends.0, ends.1, cx)),
        };
        // Off the tools it is the page's margin: a press there leaves the
        // keyboard where it is.
        Some(div().w_full().flex_shrink_0().px(px(SHEET_MARGIN)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(row).into_any_element())
    }

    /// How a text is written, by its encoding and its line breaks, for one
    /// shown so, and how wide the words stand.
    fn written_said(&self, cx: &App) -> Option<(SharedString, f32)> {
        let (coding, ends) = self.pane.as_ref()?.read(cx).written_how()?;
        let said = SharedString::from(format!("{}  {ends}", coding.choice()));
        let wide = ribbon::measure(&said, 12., FontWeight::NORMAL, cx) + 16.;
        Some((said, wide))
    }

    /// The button that says it, and drops the menu that changes it
    /// (`pane/written.rs`): `share` of the way from its icon to its words.
    fn render_written(&self, pane: &Entity<Pane>, said: SharedString, wide: f32, share: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let (pane, anchors) = (pane.clone(), self.written_at.clone());
        let part = |there: f32| h_flex().absolute().inset_0().justify_center().opacity((2. * there - 1.).max(0.));
        let hint = SharedString::from(format!("{} · {said}", t("Encoding and Line Breaks")));
        div()
            .id("written")
            .relative()
            .w(px(wide))
            .h(px(crate::office_ui::button()))
            .flex_shrink_0()
            .overflow_hidden()
            .rounded(px(6.))
            .text_size(px(12.))
            .text_color(theme.muted_foreground)
            .whitespace_nowrap()
            .cursor_pointer()
            .lights("written", theme.foreground.opacity(0.07))
            .child(crate::widgets::anchor(&anchors, "written"))
            .when(share < 0.5, |d| d.child(part(1. - share).child(Icon::default().path("icons/file-code.svg").with_size(px(crate::office_ui::icon_w())))))
            .when(share > 0.5, |d| d.child(part(share).child(said)))
            .when(share > 0. && share < 1., |d| d.child(crate::widgets::next_frame()))
            .when(share <= 0., |d| d.managed_tooltip(move |window, cx| crate::widgets::tip(hint.clone(), window, cx)))
            .on_click(move |_, window, cx| {
                swallow_click(window, cx);
                let under = anchors.borrow().get("written").copied();
                if let Some(under) = under {
                    pane.update(cx, |p, cx| p.written_menu(under, cx));
                }
            })
            .into_any_element()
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
        let parts = vec![out.on_click(does(|p, cx| p.zoom_step(Some(false), cx))).into_any_element(), how, closer.on_click(does(|p, cx| p.zoom_step(Some(true), cx))).into_any_element()];
        crate::office_ui::view_row(parts, None, crate::office_ui::zoom_w(share, cx), share).into_any_element()
    }

    /// The panel beside the file out or away: lit while it is out, pale
    /// until the file is read.
    fn render_beside(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if crate::panel::is_apart() && !self.looks(cx) {
            return None;
        }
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

    fn tool_cell(&self, id: &'static str, icon: &'static str, words: SharedString, lit: bool, takes: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        crate::office_ui::strip_button(id, icon, words, if lit { crate::office_ui::Lit::On } else { crate::office_ui::Lit::Off }, takes, cx.theme())
    }
}
