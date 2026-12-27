//! The tools' row over the sheet: at its left end what puts the panel beside
//! the file out and away, saves and undoes, over the page the tools, and at
//! its right the two ways the file is seen.
//! Each is there for the kinds of file that have it, and none that a product
//! has in a head of its own (`Acts::Apart`). The tools are drawn by
//! `ribbon.rs` in every kind: in pages with names for Word, Excel and
//! PowerPoint, in one for the rest. Where in the file it is and how large it
//! shows is said at the window's foot (`foot.rs`).

use super::acts::ways_w;
use super::*;
use crate::ribbon::{self, Dress, Ribbon};
use crate::widgets::Lights as _;
use crate::pane::{shows_two_ways, ToolSet};

/// Between two buttons.
const TOOL_GAP: f32 = 2.;

/// What gives way in a row of pages as the room goes, in order: the room round
/// the pages, their place in the middle, and then their names, which go one at
/// a time, but never the one of the page showing.
const GIVING: [(Dress, bool); 6] = [(Dress::Roomy, true), (Dress::Tight, true), (Dress::Tight, false), (Dress::Icons, false), (Dress::One, false), (Dress::Mark, false)];

/// Whether the tools of a text of words are the product's to draw.
pub(super) fn drawn_by_product() -> bool {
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
            // Only looked at: what goes through its pages.
            FileBody::Pdf if p.looks() => true,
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
            _ => shows_two_ways(v) || (self.beside(cx).is_some() && !crate::panel::is_apart()),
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
    /// middle, the find at the right where it is in no page (`finding`, whether
    /// it is out), and under them the tools of the page showing, in the middle
    /// too.
    fn render_pages<V: Ribbon>(&self, of: &Entity<V>, dirty: bool, whole: f32, finding: Option<bool>, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let beside = self.render_beside(cx);
        let apart = crate::host::acts_apart();
        let step = crate::office_ui::step();
        let first = if beside.is_some() { step + crate::office_ui::hairline_w() } else { 0. };
        let find = finding.filter(|_| !apart).map(|out| self.find_button(out, cx));
        let (right, aside) = (if find.is_some() { step } else { 0. }, self.aside);
        let dressed = |left: f32, cx: &App| {
            let fits = |&(dress, middle): &(Dress, bool)| ribbon::fits(of.read(cx), whole, (left, right), dress, middle, cx);
            GIVING.into_iter().find(fits).unwrap_or(GIVING[GIVING.len() - 1]).0
        };
        // The pages keep side by side before what is done to the file does.
        let one = !apart && dressed(first + 3. * step, cx).alone();
        let (file, file_w) = (!apart).then(|| self.file_ends(dirty, one, cx)).unzip();
        let left = first + file_w.unwrap_or(0.);
        let dress = dressed(left, cx);
        let (names, tools) = of.update(cx, |v, cx| (ribbon::names(v, whole, aside, (left, right), dress, cx), ribbon::tools(v, whole, aside, cx)));
        let layers = crate::look::layers(&theme);
        let ends = h_flex().gap(px(TOOL_GAP)).when_some(beside, |d, b| d.child(b).when(!apart, |d| d.child(crate::office_ui::divider(&theme)))).children(file);
        v_flex()
            .w_full()
            .flex_shrink_0()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(h_flex().relative().w_full().h(px(ribbon::names_h())).px(px(SHEET_MARGIN)).justify_between().items_center().bg(layers.chrome).border_b_1().border_color(theme.border).child(ends).children(find).child(div().absolute().top_0().left(px(SHEET_MARGIN)).h_full().child(names)))
            .child(div().w_full().px(px(SHEET_MARGIN)).bg(layers.tools).child(tools))
            .into_any_element()
    }

    /// The row, for a file that has one.
    pub(super) fn render_tools(&self, whole: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.has_row(cx) {
            return None;
        }
        if let Some(word) = self.pane.clone().and_then(|p| p.read(cx).word_here()) {
            let dirty = word.read(cx).dirty();
            let finding = word.read(cx).finding();
            return Some(self.render_pages(&word, dirty, whole, Some(finding), cx));
        }
        if let Some(deck) = self.pane.clone().and_then(|p| p.read(cx).deck().cloned()) {
            let dirty = deck.read(cx).dirty();
            return Some(self.render_pages(&deck, dirty, whole, None, cx));
        }
        let sheet = self.pane.clone().and_then(|p| p.read(cx).grid().cloned());
        if let Some(book) = sheet.as_ref().filter(|s| s.read(cx).data.book().is_some()) {
            let dirty = book.read(cx).dirty(cx);
            let finding = book.read(cx).finding();
            return Some(self.render_pages(book, dirty, whole, Some(finding), cx));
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
        enum Of {
            Sheet(ribbon::Made<crate::sheet::SheetPane>),
            Pane(ribbon::Made<Pane>),
        }
        let made = match &sheet {
            Some(sheet) => Of::Sheet(ribbon::made(sheet.read(cx))),
            None => Of::Pane(ribbon::made(pane.read(cx))),
        };
        if !apart && self.written(cx).is_some() {
            let dirty = self.is_dirty(cx);
            if left_w > 0. {
                (left, left_w) = (left.child(crate::office_ui::divider(cx.theme())), left_w + crate::office_ui::hairline_w());
            }
            // Before a tool has to go into the menu these are one button.
            let ends = (left_w + 3. * step, if self.two_ways(cx) { ways_w() + 8. } else { 0. });
            let one = !match &made {
                Of::Sheet(made) => ribbon::all_stand(made, whole, ends, cx),
                Of::Pane(made) => ribbon::all_stand(made, whole, ends, cx),
            };
            let (file, wide) = self.file_ends(dirty, one, cx);
            left = left.child(file);
            left_w += wide;
            if let Some((mark, wide)) = pane.update(cx, |p, cx| p.mark_up(whole, cx)) {
                left = left.child(crate::office_ui::divider(cx.theme())).child(mark);
                left_w += crate::office_ui::hairline_w() + wide;
            }
        }
        if let Some(ways) = if apart { None } else { self.ways_switch(cx) } {
            (right, right_w) = (right.child(ways), ways_w());
        }
        // Between the last tool and them, for the button to the other rows.
        let ends = ((left.into_any_element(), left_w), (div().pl(px(8.)).child(right).into_any_element(), if right_w > 0. { right_w + 8. } else { 0. }));
        let aside = self.aside;
        let row = match (made, &sheet) {
            (Of::Sheet(made), Some(sheet)) => sheet.update(cx, |s, cx| ribbon::bar_of(s, made, whole, aside, ends.0, ends.1, cx)),
            (Of::Pane(made), _) => pane.update(cx, |p, cx| ribbon::bar_of(p, made, whole, aside, ends.0, ends.1, cx)),
            _ => return None,
        };
        // Off the tools it is the page's margin: a press there leaves the
        // keyboard where it is.
        let ground = crate::look::layers(cx.theme()).chrome;
        Some(div().w_full().flex_shrink_0().px(px(SHEET_MARGIN)).bg(ground).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(row).into_any_element())
    }

    /// How a text is written, by its encoding and its line breaks, for one
    /// shown so, and how wide the words stand.
    pub(super) fn written_said(&self, cx: &App) -> Option<(SharedString, f32)> {
        let (coding, ends) = self.pane.as_ref()?.read(cx).written_how()?;
        let said = SharedString::from(format!("{}  {ends}", coding.choice()));
        let wide = ribbon::measure(&said, 11.5, FontWeight::NORMAL, cx) + 16.;
        Some((said, wide))
    }

    /// The button that says it, and drops the menu that changes it
    /// (`pane/written.rs`): `share` of the way from its icon to its words.
    pub(super) fn render_written(&self, pane: &Entity<Pane>, said: SharedString, wide: f32, share: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = crate::look::on_chrome(cx.theme());
        let (pane, anchors) = (pane.clone(), self.written_at.clone());
        let part = |there: f32| h_flex().absolute().inset_0().justify_center().opacity((2. * there - 1.).max(0.));
        let hint = SharedString::from(format!("{} · {said}", t("Encoding and Line Breaks")));
        div()
            .id("written")
            .relative()
            .w(px(wide))
            .h(px(20.))
            .flex_shrink_0()
            .overflow_hidden()
            .rounded(px(5.))
            .text_size(px(11.5))
            .text_color(theme.muted_foreground)
            .whitespace_nowrap()
            .cursor_pointer()
            .lights("written", theme.foreground.opacity(0.07))
            .child(crate::widgets::anchor(&anchors, "written"))
            .when(share < 0.5, |d| d.child(part(1. - share).child(Icon::default().path("icons/file-code.svg").with_size(px(13.)))))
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
