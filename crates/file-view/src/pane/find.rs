//! The find of a text, whichever way it shows: one card at the top right of
//! the page, over it, as every kind of file has (`widgets::find_card`). What it
//! looks through is the rendered editor's, the code editor's own search, the
//! reading view's or a web page's (`Side`), and a turn from one side to the
//! other takes the find along.

use gpui_component::input::{EditorState, IndentInline, InputEvent, InputState, OutdentInline, SearchOptions};

use super::*;
use crate::i18n::phrase;
use crate::widgets::{card_button, find_card};
use file_core::doc_edit::FindOptions;

actions!(pane_find, [FindCase, FindWhole, FindRegex, FindAll]);

/// What a find looks through.
enum Side {
    /// A text written in as it reads.
    Doc(Entity<crate::live::Editor>),
    /// A text as it is written.
    Code(Entity<EditorState>),
    /// A text or a notebook that is only read.
    Read,
    /// A page of HTML in the system's view.
    Page,
}

/// Its name, to know a turn by.
#[derive(Clone, Copy, PartialEq)]
enum Which {
    Doc,
    Code,
    Read,
    Page,
}

impl Side {
    fn which(&self) -> Which {
        match self {
            Side::Doc(_) => Which::Doc,
            Side::Code(_) => Which::Code,
            Side::Read => Which::Read,
            Side::Page => Which::Page,
        }
    }
}

/// What was found: how many, which it stands on from 1 (0 for none yet), and
/// whether the words are a regular expression that does not read.
#[derive(Default)]
pub(super) struct Found {
    pub(super) count: usize,
    pub(super) at: usize,
    bad: bool,
}

/// The card: whether it is out, its fields and how the words are read.
pub(crate) struct FindBar {
    pub(super) open: bool,
    with_open: bool,
    pub(super) words: Entity<InputState>,
    with: Entity<InputState>,
    case: bool,
    whole: bool,
    regex: bool,
    side: Option<Which>,
    /// The pages in the text's frames are looked through too, and which match of
    /// theirs it is on, by its frame's line (`find_pages.rs`).
    /// The words the product's own bar asks for (`Pane::find_words`), in place of
    /// the card's, which stays in; and the find begins at the caret, once there
    /// is something to look through.
    pub(super) asked: Option<String>,
    pub(super) from_here: bool,
    pub(super) in_pages: bool,
    pub(super) on_page: Option<(usize, usize)>,
    _subs: [Subscription; 2],
}

impl FindBar {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Pane>) -> Self {
        let words = cx.new(|cx| InputState::new(window, cx).placeholder(t("Find")));
        let with = cx.new(|cx| InputState::new(window, cx).placeholder(t("Replace")));
        let subs = [
            cx.subscribe_in(&words, window, |this, _, ev: &InputEvent, _, cx| match ev {
                InputEvent::Change if this.finder.open => this.find_run(cx),
                InputEvent::PressEnter { shift, .. } if this.finder.open => this.find_step(!*shift, cx),
                _ => {}
            }),
            cx.subscribe_in(&with, window, |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { secondary, .. } if this.finder.open => this.find_replace(*secondary, window, cx),
                _ => {}
            }),
        ];
        FindBar { open: false, with_open: false, words, with, case: false, whole: false, regex: false, side: None, asked: None, from_here: false, in_pages: false, on_page: None, _subs: subs }
    }

    fn query(&self, cx: &App) -> String {
        self.asked.clone().unwrap_or_else(|| self.words.read(cx).value().to_string())
    }

    /// The words looked for with no pattern in them, which pages are not looked
    /// through for, and how they are read.
    pub(super) fn plain_words(&self, cx: &App) -> (String, bool, bool) {
        (if self.reads_as().2 { String::new() } else { self.query(cx) }, self.reads_as().0, self.reads_as().1)
    }

    /// Whether case tells, whole words only, and a pattern: the card's three,
    /// and none of them for a bar of the product's.
    fn reads_as(&self) -> (bool, bool, bool) {
        if self.asked.is_some() { (false, false, false) } else { (self.case, self.whole, self.regex) }
    }

    fn options(&self) -> FindOptions {
        let (case, whole_word, regex) = self.reads_as();
        FindOptions { case_insensitive: !case, whole_word, regex }
    }

    fn code_options(&self) -> SearchOptions {
        let (case, whole_word, regex) = self.reads_as();
        SearchOptions { case_insensitive: !case, whole_word, regex }
    }
}

impl Pane {
    /// What the find looks through as the file shows now. None for a kind with
    /// a pane and a find of its own.
    fn find_side(&self) -> Option<Side> {
        if let Some(editor) = self.canvas() {
            return Some(Side::Doc(editor));
        }
        if self.writes_here() {
            return self.editor.as_ref().map(|ed| Side::Code(ed.state.clone()));
        }
        if self.page_here() {
            return Some(Side::Page);
        }
        self.text_find_here().then_some(Side::Read)
    }

    /// Whether the card is out: a find of the product's has none.
    pub(super) fn text_card_out(&self) -> bool {
        self.finder.open && self.finder.asked.is_none()
    }

    /// Whether there is a text here to look through.
    pub(crate) fn find_here(&self) -> bool {
        self.find_side().is_some()
    }

    /// Whether the pane shows a file as it reads, drawn by the markdown view and
    /// not written in.
    pub(crate) fn text_find_here(&self) -> bool {
        self.showing()
            && self.view.as_ref().is_some_and(|v| match &v.body {
                FileBody::Markdown(_) => !self.raw && !self.doc_editable(),
                FileBody::Notebook(_) => !self.raw && !self.doc_editable(),
                _ => false,
            })
    }

    /// The reading view marks what the find is at.
    pub(super) fn read_finds(&self) -> bool {
        self.finder.open && self.text_find_here()
    }

    pub(super) fn text_find_replacing(&self) -> bool {
        self.finder.open && self.finder.with_open
    }

    pub(super) fn text_find_held(&self, window: &Window, cx: &App) -> bool {
        [&self.finder.words, &self.finder.with].iter().any(|f| f.read(cx).focus_handle(cx).is_focused(window))
    }

    fn find_replaces(&self, side: &Side, cx: &App) -> bool {
        match side {
            Side::Doc(e) => !e.read(cx).locked(),
            Side::Code(s) => s.read(cx).is_replaceable(),
            Side::Read | Side::Page => false,
        }
    }

    /// The card out, or asked for again from the text: the words selected on
    /// one line are what is looked for, else those last looked for, with the
    /// keyboard in its field, or in the other with `replace`.
    pub(crate) fn text_find_open(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(side) = self.find_side() else { return false };
        self.line_shut(true, window, cx);
        // A press in a web page had given it the keyboard.
        if let Side::Page = side {
            crate::sys::keys_to_window(window);
        }
        let chosen = match &side {
            Side::Doc(e) => e.update(cx, |e, _| e.begin_find().or_else(|| e.sought())),
            Side::Code(s) => {
                let s = s.read(cx);
                let picked = Some(s.text().slice(s.selected_range()).to_string()).filter(|w| !w.is_empty() && !w.contains(['\n', '\r']));
                picked.or_else(|| Some(s.search_session().query.clone())).filter(|w| !w.is_empty())
            }
            _ => None,
        };
        if let Some(words) = chosen {
            self.finder.words.update(cx, |s, cx| s.set_value(words, window, cx));
        }
        self.finder.asked = None;
        self.finder.open = true;
        self.finder.with_open |= replace;
        let to = if replace && self.find_replaces(&side, cx) && !self.finder.words.read(cx).value().is_empty() { &self.finder.with } else { &self.finder.words };
        to.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        self.find_begin(&side, false, cx);
        true
    }

    /// The find begun on a side: with `quiet` the page and the caret stay.
    fn find_begin(&mut self, side: &Side, quiet: bool, cx: &mut Context<Self>) {
        self.finder.side = Some(side.which());
        let words = self.finder.query(cx);
        let (options, code) = (self.finder.options(), self.finder.code_options());
        match side {
            Side::Doc(e) => e.update(cx, |e, cx| if quiet { e.find_quietly(&words, options, cx) } else { e.find_with(&words, options, cx) }),
            Side::Code(s) => s.update(cx, |s, cx| {
                // Before it is open the words move nothing.
                s.set_search_options(words.clone(), code, cx);
                s.open_search(false, cx);
                s.set_search_options(words, code, cx);
            }),
            Side::Read | Side::Page => self.find_run(cx),
        }
        cx.notify();
    }

    /// A file turned to its other side, or read anew as another kind, with the
    /// find out: it goes on there. Called at every draw.
    pub(super) fn find_follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_pages_sync(window, cx);
        if !self.finder.open {
            return;
        }
        let side = self.find_side();
        if side.as_ref().map(Side::which) == self.finder.side {
            return;
        }
        self.find_end(cx);
        match side {
            Some(side) => {
                let here = std::mem::take(&mut self.finder.from_here);
                if let (true, Side::Doc(e)) = (here, &side) {
                    e.update(cx, |e, _| e.begin_find());
                }
                self.find_begin(&side, !here, cx);
            }
            // Still being read.
            None if self.reading => {}
            None => self.text_find_close(window, cx),
        }
    }

    /// The side the find was on lets it go.
    pub(super) fn find_end(&mut self, cx: &mut Context<Self>) {
        match self.finder.side.take() {
            Some(Which::Doc) => {
                if let Some(e) = self.doc_canvas.as_ref().map(|c| c.editor.clone()) {
                    e.update(cx, |e, cx| e.end_find(cx));
                }
            }
            Some(Which::Code) => {
                if let Some(s) = self.editor.as_ref().map(|ed| ed.state.clone()) {
                    s.update(cx, |s, cx| s.close_search(cx));
                }
            }
            Some(Which::Read) => self.text_find.set_query("", false),
            Some(Which::Page) => {
                self.page_found = None;
                if let Some(web) = &self.html_web {
                    web.find("");
                }
            }
            None => {}
        }
    }

    pub(crate) fn text_find_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_end(cx);
        self.finder.open = false;
        let focus = match self.find_side() {
            Some(Side::Doc(e)) => e.read(cx).keyboard(),
            Some(Side::Code(s)) => s.read(cx).focus_handle(cx),
            // The page has its keys back.
            Some(Side::Page) => self.html_web.as_ref().and_then(|web| web.under()).map_or(self.focus.clone(), |under| under.focus_handle(cx)),
            _ => self.focus.clone(),
        };
        window.focus(&focus, cx);
        cx.notify();
    }

    /// The field's words, and how they are read, are what is looked for, from
    /// where the find began.
    pub(crate) fn find_run(&mut self, cx: &mut Context<Self>) {
        let words = self.finder.query(cx);
        let (options, code) = (self.finder.options(), self.finder.code_options());
        match self.find_side() {
            Some(Side::Doc(e)) => e.update(cx, |e, cx| e.find_with(&words, options, cx)),
            Some(Side::Code(s)) => s.update(cx, |s, cx| s.set_search_options(words, code, cx)),
            Some(Side::Page) => {
                if let Some(web) = &self.html_web {
                    web.find(&words);
                }
                if words.trim().is_empty() {
                    self.page_found = None;
                }
            }
            Some(Side::Read) => {
                self.text_find.set_query(&words, self.finder.reads_as().0);
                self.text_find_due.set(true);
            }
            None => {}
        }
        cx.notify();
    }

    /// The next one, or the one before.
    pub fn find_step(&mut self, on: bool, cx: &mut Context<Self>) {
        let by = if on { 1 } else { -1 };
        if self.find_step_pages(on, cx) {
            return cx.notify();
        }
        match self.find_side() {
            Some(Side::Doc(e)) => e.update(cx, |e, cx| e.find_step(by, cx)),
            Some(Side::Code(s)) => {
                s.update(cx, |s, cx| if on { s.next_search_match(cx) } else { s.previous_search_match(cx) });
            }
            Some(Side::Page) => {
                if let Some(web) = &self.html_web {
                    web.find_step(by);
                }
            }
            Some(Side::Read) => {
                self.text_find.step(by);
                self.text_find_due.set(true);
            }
            None => {}
        }
        cx.notify();
    }

    fn find_replace(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let with = self.finder.with.read(cx).value().to_string();
        match self.find_side() {
            Some(Side::Doc(e)) => e.update(cx, |e, cx| if all { e.replace_all_found(&with, cx) } else { e.replace_found(&with, cx) }),
            Some(Side::Code(s)) => s.update(cx, |s, cx| {
                if all {
                    s.replace_all_search_matches(&with, window, cx);
                } else {
                    s.replace_current_search_match(&with, window, cx);
                }
            }),
            _ => {}
        }
        cx.notify();
    }

    /// ⌥↩: every match selected, a caret at each, with the card away and the
    /// keyboard in the words.
    fn find_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.found_now(cx).count == 0 {
            return;
        }
        match self.find_side() {
            Some(Side::Doc(e)) => {
                e.update(cx, |e, cx| e.take_found(cx));
                self.text_find_close(window, cx);
            }
            Some(Side::Code(s)) => {
                self.text_find_close(window, cx);
                s.update(cx, |s, cx| s.select_search_matches(cx));
            }
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn found_now(&self, cx: &App) -> Found {
        match self.find_side() {
            Some(Side::Doc(e)) => {
                let (count, at, bad) = e.read(cx).find_state();
                let (count, at) = self.found_with_pages(cx).unwrap_or((count, at));
                Found { count, at, bad }
            }
            Some(Side::Code(s)) => {
                let find = s.read(cx).search_session();
                let count = find.matcher.len();
                Found { count, at: if find.on && count > 0 { find.matcher.current_match_index() + 1 } else { 0 }, bad: find.matcher.is_invalid() }
            }
            Some(Side::Read) => {
                let count = self.text_find.count();
                Found { count, at: if count > 0 { self.text_find.current() + 1 } else { 0 }, bad: false }
            }
            Some(Side::Page) => self.page_found.map_or(Found::default(), |(count, at)| Found { count, at: if count > 0 { at + 1 } else { 0 }, bad: false }),
            None => Found::default(),
        }
    }

    /// A file that is only read, selected whole. False where the file is
    /// drawn another way.
    pub(crate) fn read_select_all(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.text_find_here() {
            return false;
        }
        match self.reading_view.borrow().clone().filter(|_| self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Markdown(_)))) {
            Some(doc) => {
                let kept = doc.read(cx).kept.clone();
                kept.select_all(cx);
            }
            None => self.read_views.select_all(cx),
        }
        cx.notify();
        true
    }

    /// The place the find is on, brought into view (`sight.rs`) once the view
    /// has painted it there: the view says where it painted the current match, a
    /// frame after it is asked for.
    pub(crate) fn text_find_show(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.text_find_due.get() || !self.read_finds() {
            return;
        }
        let Some(b) = self.text_find.current_bounds() else {
            // Until the view has looked for these words. With none in it
            // there is nothing to wait for: asked for all the same, the
            // window was drawn at every frame for as long as the find was
            // open.
            if self.text_find.count() > 0 || !self.text_find.painted() && !self.text_find.query().is_empty() {
                let entity = cx.entity();
                window.on_next_frame(move |_, cx| entity.update(cx, |_, cx| cx.notify()));
            }
            return;
        };
        self.text_find_due.set(false);
        let view = self.scroll.bounds();
        let at = self.scroll.offset();
        let down = view.top() + at.y;
        if let Some(to) = jumped(b.top() - down, b.bottom() - down, at.y, view.size.height) {
            self.scroll.set_offset(point(at.x, to.clamp(-self.scroll.max_offset().y, px(0.))));
            cx.notify();
        }
    }

    /// The card, over the page's top right corner; `w` is the page's width.
    pub(super) fn draw_find(&self, w: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let side = self.find_side().filter(|_| self.text_card_out())?;
        let theme = cx.theme().clone();
        let Found { count, at, bad } = self.found_now(cx);
        let empty = self.finder.words.read(cx).value().is_empty();
        let figure = if empty { String::new() } else if count == 0 { "0".into() } else { format!("{at} / {count}") };
        let b = |id: &'static str, icon: &'static str, words: &'static str, on: bool, live: bool| card_button(id, icon, t(words), on, live, &theme);
        let replaces = self.find_replaces(&side, cx);
        // Whole words and regular expressions are not the reading view's, and
        // how a page is read is the page's.
        let (case, more) = match side {
            Side::Doc(_) | Side::Code(_) => (true, true),
            Side::Read => (true, false),
            Side::Page => (false, false),
        };
        let (field, apart) = crate::widgets::find_field(w, 3 + usize::from(replaces) + usize::from(more), usize::from(case) + 2 * usize::from(more));
        let mut options = Vec::new();
        if case {
            options.push(b("file-find-case", "icons/case-sensitive.svg", phrase("Match Case"), self.finder.case, true).on_click(cx.listener(|this, _, _, cx| this.find_as(|f| f.case = !f.case, cx))).into_any_element());
        }
        if more {
            options.extend([b("file-find-whole", "icons/whole-word.svg", phrase("Whole Word"), self.finder.whole, true).on_click(cx.listener(|this, _, _, cx| this.find_as(|f| f.whole = !f.whole, cx))).into_any_element(), b("file-find-regex", "icons/regex.svg", phrase("Regular Expression"), self.finder.regex, true).on_click(cx.listener(|this, _, _, cx| this.find_as(|f| f.regex = !f.regex, cx))).into_any_element()]);
        }
        let indent = if replaces { crate::widgets::FIND_STEP } else { 0. };
        let top = h_flex()
            .gap(px(2.))
            .when(replaces, |d| {
                d.child(b("file-find-more", if self.finder.with_open { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" }, phrase("Replace"), false, true).on_click(cx.listener(|this, _, _, cx| {
                    this.finder.with_open = !this.finder.with_open;
                    cx.notify();
                })))
            })
            .child(div().w(px(field)).child(crate::widgets::find_input(&self.finder.words).when(bad, |d| d.text_color(theme.danger)).suffix(div().pl(px(6.)).text_size(px(crate::touch::by(11., 13.))).text_color(theme.muted_foreground).child(figure))))
            .children(if apart { Vec::new() } else { std::mem::take(&mut options) })
            .child(b("file-find-prev", "icons/chevron-up.svg", phrase("Previous (⇧⌘G)"), false, count > 0).on_click(cx.listener(|this, _, _, cx| this.find_step(false, cx))))
            .child(b("file-find-next", "icons/chevron-down.svg", phrase("Next (⌘G)"), false, count > 0).on_click(cx.listener(|this, _, _, cx| this.find_step(true, cx))))
            .when(more, |d| d.child(b("file-find-all", "icons/select-all.svg", phrase("Select All Matches (⌥↩)"), false, count > 0).on_click(cx.listener(|this, _, window, cx| this.find_all(window, cx)))))
            .child(b("file-find-close", "icons/close.svg", phrase("Close"), false, true).on_click(cx.listener(|this, _, window, cx| this.text_find_close(window, cx))));
        let under = (replaces && self.finder.with_open).then(|| {
            h_flex()
                .gap(px(2.))
                .pl(px(indent))
                .child(div().w(px(field)).child(crate::widgets::find_input(&self.finder.with)))
                .child(b("file-replace", "icons/replace.svg", phrase("Replace"), false, count > 0).on_click(cx.listener(|this, _, window, cx| this.find_replace(false, window, cx))))
                .child(b("file-replace-all", "icons/replace-all.svg", phrase("Replace All"), false, count > 0).on_click(cx.listener(|this, _, window, cx| this.find_replace(true, window, cx))))
        });
        let card = find_card("file-find", if self.find_hangs() { 10. } else { 4. }, &theme)
            .key_context(FIND_CONTEXT)
            // A field has said ↩ was pressed, and lets the key go on: a key held,
            // which no one takes, comes back to it as a letter and steps once more.
            .on_action(|_: &gpui_component::input::Enter, _, _| {})
            .on_action(cx.listener(|this, _: &IndentInline, window, cx| this.find_other_field(window, cx)))
            .on_action(cx.listener(|this, _: &OutdentInline, window, cx| this.find_other_field(window, cx)))
            .when(case, |d| d.on_action(cx.listener(|this, _: &FindCase, _, cx| this.find_as(|f| f.case = !f.case, cx))))
            .when(more, |d| {
                d.on_action(cx.listener(|this, _: &FindWhole, _, cx| this.find_as(|f| f.whole = !f.whole, cx)))
                    .on_action(cx.listener(|this, _: &FindRegex, _, cx| this.find_as(|f| f.regex = !f.regex, cx)))
                    .on_action(cx.listener(|this, _: &FindAll, window, cx| this.find_all(window, cx)))
            })
            .child(top)
            .children(crate::widgets::find_options(apart, indent, options))
            .children(under);
        Some(match side {
            Side::Page if !self.find_hangs() => div().relative().w_full().flex_shrink_0().h(px(46.)).child(card).into_any_element(),
            _ => card.into_any_element(),
        })
    }

    /// Whether the card stands over the page: where the system draws a web page over all of the window's, it is in a strip above it.
    pub(super) fn find_hangs(&self) -> bool {
        !self.page_here() || self.html_web.as_ref().is_some_and(|web| web.under().is_some())
    }

    fn find_as(&mut self, change: impl FnOnce(&mut FindBar), cx: &mut Context<Self>) {
        change(&mut self.finder);
        self.find_run(cx);
    }

    /// ⇥ goes between the card's two fields.
    fn find_other_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.finder.words.read(cx).focus_handle(cx);
        let to = if self.finder.with_open && first.is_focused(window) { self.finder.with.read(cx).focus_handle(cx) } else { first };
        window.focus(&to, cx);
    }
}
