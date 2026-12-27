use crate::input::InputModeKind;
use gpui::{Context, Window};
use regex::Regex;
use ropey::Rope;
use std::{ops::Range, rc::Rc};

use super::{
    InputBaseState, Replace, RopeExt as _, Search, movement::MoveDirection,
};

/// Stateful, presentation-independent search engine used by text inputs.
///
/// Studio: a regular expression, with the query escaped unless `regex`,
/// and whole words kept by the characters around a match, where upstream
/// has one literal through AhoCorasick, case folded for ASCII only.
#[derive(Debug, Clone)]
pub struct SearchMatcher {
    text: Rope,
    pub query: Option<Regex>,
    regex: bool,
    invalid: bool,
    matched_ranges: Rc<Vec<Range<usize>>>,
    current_match_ix: usize,
    replacing: bool,
    whole_word: bool,
}

/// Studio: how a query matches: case, whole words, a regular expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchOptions {
    pub case_insensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

/// One search over an input: the query, how the built-in panel shows it, and
/// its matches. Read it through [`InputBaseState::search_session`]; it is
/// written only through the input state's search methods, and it grows, so
/// build it with `Default` and do not destructure it exhaustively.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct SearchSession {
    /// The built-in search panel is showing.
    pub open: bool,
    pub replace_mode: bool,
    pub case_insensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
    pub query: String,
    pub replacement: String,
    pub anchor_offset: Option<usize>,
    pub matcher: SearchMatcher,
    /// A search is in progress and its matches are highlighted: the panel is
    /// open, or a query was set without it and not closed since.
    active: bool,
    /// Studio: counts the opens, so a panel shows the query anew at an
    /// open and not at each change its own typing makes.
    pub opened: u64,
    /// Studio: when it was closed, so the panel is drawn while it goes
    /// (`closing`).
    pub closed_at: Option<std::time::Instant>,
    /// Studio: the find stands on its match. Opened on the words it had, it
    /// does not until they change or a step is asked for, and the view stays
    /// where it is read.
    pub on: bool,
    /// Studio: the application draws the find's card itself.
    pub apart: bool,
}

/// Studio: where a view `room` tall and scrolled to `at` goes for a match from
/// `top` to `bottom` of the text: none while it is well in sight, else where it
/// stands in the upper part. The figures are those of the file crate's
/// `sight.rs`, which this cannot reach: a change to one is made in both.
fn jump(top: f32, bottom: f32, at: f32, room: f32) -> Option<f32> {
    if room <= 0. {
        return None;
    }
    let seen = top >= at + 56f32.min(room / 6.) && bottom <= at + (room * 0.8).max(room - 160.);
    (!seen).then(|| (top - room * 0.25).max(0.))
}

/// Studio: how long the search panel takes to open or close.
pub const SEARCH_ANIM: std::time::Duration = std::time::Duration::from_millis(200);

impl Default for SearchSession {
    fn default() -> Self {
        Self {
            open: false,
            active: false,
            replace_mode: false,
            case_insensitive: true,
            whole_word: false,
            regex: false,
            query: String::new(),
            replacement: String::new(),
            anchor_offset: None,
            matcher: SearchMatcher::new(),
            opened: 0,
            closed_at: None,
            on: false,
            apart: false,
        }
    }
}

impl SearchSession {
    pub(crate) fn open(&mut self, replace_mode: bool, replaceable: bool) {
        // Studio: asked again while open, it stays as it is: counted as
        // another opening, the panel went and came in again.
        if !self.open {
            self.opened += 1;
        }
        self.open = true;
        self.closed_at = None;
        self.active = true;
        self.replace_mode = replace_mode && replaceable;
    }

    /// Start a search without the built-in panel. A custom search UI drives
    /// the session through [`InputBaseState::set_search_query`], and the
    /// editor highlights the matches the same way it does for the panel.
    pub(crate) fn activate(&mut self) {
        self.active = true;
    }

    pub(crate) fn close(&mut self) {
        if self.open {
            self.closed_at = Some(std::time::Instant::now());
        }
        self.open = false;
        self.active = false;
    }

    /// Studio: closed a moment ago, the panel still drawn, going.
    pub fn closing(&self) -> bool {
        !self.open && self.closed_at.is_some_and(|at| at.elapsed() < SEARCH_ANIM)
    }

    /// Studio: how the query matches now.
    pub fn options(&self) -> SearchOptions {
        SearchOptions { case_insensitive: self.case_insensitive, whole_word: self.whole_word, regex: self.regex }
    }

    fn set_options(&mut self, query: impl Into<String>, options: SearchOptions) -> bool {
        let query = query.into();
        if self.query == query && self.options() == options {
            return false;
        }
        self.query = query;
        self.case_insensitive = options.case_insensitive;
        self.whole_word = options.whole_word;
        self.regex = options.regex;
        self.matcher.set_query(&self.query, options);
        true
    }

    /// Whether a search is in progress: the built-in panel is open, or a
    /// query was set without it and [`InputBaseState::close_search`] has not
    /// run since. Matches are highlighted while this holds.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Whether matches must be whole words. Set through the input state's
    /// [`InputBaseState::set_search_whole_word`] or the panel's toggle.
    pub fn is_whole_word(&self) -> bool {
        self.matcher.is_whole_word()
    }

    pub(crate) fn update_query(&mut self, query: impl Into<String>, case_insensitive: bool) {
        self.set_options(query, SearchOptions { case_insensitive, ..self.options() });
    }
}

impl<M: InputModeKind> InputBaseState<M> {
    /// Studio: the find's card is the application's to draw and to open
    /// (`open_search`): its keys go on to the window, and no panel is drawn.
    pub fn set_search_apart(&mut self, cx: &mut Context<Self>) {
        self.searchable = false;
        self.search_session.apart = true;
        cx.notify();
    }

    /// Open the search session, or re-invoke it if it is already open.
    ///
    /// This is not idempotent: every call advances
    /// [`InputBaseState::search_activation_revision`], and the presentation
    /// layer answers that by re-focusing the search field and selecting its
    /// contents, the same as pressing the shortcut a second time. Call it from
    /// an action or another user gesture, never from a render pass or an
    /// observer that runs every frame — that would re-select the field under
    /// the user on every frame and make it impossible to type.
    pub fn open_search(&mut self, replace_mode: bool, cx: &mut Context<Self>) {
        if !self.searchable && !self.search_session.apart {
            return;
        }
        self.search_activation_revision = self.search_activation_revision.wrapping_add(1);
        self.search_session
            .open(replace_mode, self.is_replaceable());
        // Studio: words on one line, as an editor's find takes them. ⌘A and
        // then ⌘F put the whole file in the field.
        let selected = self.selected_text().to_string();
        let on_one_line = !selected.is_empty() && !selected.contains(['\n', '\r']);
        let query = if on_one_line { selected.clone() } else { self.search_session.query.clone() };
        // The words selected are the match it is on.
        self.search_session.on = !selected.is_empty() && query == selected;
        // Studio: the find starts from the selection, or the caret, as an
        // editor's does, so a word selected is the match it is on; from
        // the view's top it was the first match in view, wherever the
        // caret was.
        let anchor = self.selected_range().start;
        self.search_session.anchor_offset = Some(anchor);
        let case_insensitive = self.search_session.case_insensitive;
        self.search_session.update_query(query, case_insensitive);
        self.search_session.matcher.update(&self.text);
        self.search_session.matcher.update_cursor_by_offset(anchor);
        cx.notify();
    }

    pub fn search_session(&self) -> &SearchSession {
        &self.search_session
    }

    /// A counter that advances every time [`InputBaseState::open_search`] runs,
    /// including while the session is already open.
    ///
    /// Re-invoking search leaves the session itself identical, so a presentation
    /// layer that decides what to rebuild by comparing session state cannot see
    /// the second request. Fold this into that comparison to notice it.
    pub fn search_activation_revision(&self) -> u64 {
        self.search_activation_revision
    }

    #[doc(hidden)]
    pub fn set_search_replace_mode(&mut self, replace_mode: bool, cx: &mut Context<Self>) {
        self.search_session.replace_mode = replace_mode && self.is_replaceable();
        cx.notify();
    }

    /// Returns true if the search panel can replace the matches.
    ///
    /// This is false when the input is not `replaceable`, or when it is
    /// `disabled` or `readonly`.
    pub fn is_replaceable(&self) -> bool {
        self.replaceable && self.is_editable()
    }

    /// Set the search query and highlight its matches.
    ///
    /// This is the entry point for a custom search UI: it needs neither
    /// `searchable` nor the built-in panel. Navigate the matches with
    /// [`InputBaseState::next_search_match`] and
    /// [`InputBaseState::previous_search_match`], read the count and the
    /// current index from [`InputBaseState::search_session`], and end the
    /// search with [`InputBaseState::close_search`].
    ///
    /// Studio: a changed query or case mode starts where the find began, at
    /// the selection or the caret. Setting the same query and case mode
    /// again retains the current occurrence.
    pub fn set_search_query(
        &mut self,
        query: impl Into<String>,
        case_insensitive: bool,
        cx: &mut Context<Self>,
    ) {
        let options = SearchOptions { case_insensitive, ..self.search_session.options() };
        self.set_search_options(query, options, cx);
    }

    /// Studio: the query with every option, as the panel's toggles set them.
    pub fn set_search_options(&mut self, query: impl Into<String>, options: SearchOptions, cx: &mut Context<Self>) {
        if !self.search_session.is_active() {
            self.search_session.anchor_offset = Some(self.selected_range().start);
        }
        self.search_session.activate();
        // Without a card it is on its match from the first.
        if !self.search_session.open {
            self.search_session.on = true;
        }
        let changed = self.search_session.set_options(query, options);
        self.sync_search_matcher();
        if changed && let Some(anchor) = self.search_session.anchor_offset {
            self.search_session.matcher.update_cursor_by_offset(anchor);
        }
        // Studio: it comes into view as its words are typed.
        if self.search_session.open && (self.search_session.on || changed) {
            self.show_match(cx);
        }
        cx.notify();
    }

    /// Studio: the match the find is on brought into view (`jump`).
    fn show_match(&mut self, cx: &mut Context<Self>) {
        let matcher = &self.search_session.matcher;
        let Some(range) = matcher.matched_ranges().get(matcher.current_match_index()).cloned() else { return };
        self.search_session.on = true;
        self.scroll_to(range.end, None, cx);
        let (Some(layout), Some(bounds)) = (self.last_layout.as_ref(), self.last_bounds.as_ref()) else { return };
        let line = f32::from(layout.line_height);
        let row = |at: usize| self.display_row(at) as f32 * line;
        let (room, now) = (f32::from(bounds.size.height), self.effective_scroll_y_f64());
        let to = jump(row(range.start), row(range.end) + line, -now as f32, room);
        let y = to.map_or(now, |to| crate::input::element::clamp_vertical_scroll_offset_f64(-f64::from(to), self.content_height_f64(), f64::from(room)));
        let x = self.deferred_scroll_offset.map_or(self.scroll_handle.offset().x, |o| o.x);
        self.deferred_scroll_offset = Some(gpui::point(x, gpui::px(y as f32)));
        self.deferred_scroll_y_f64 = Some(y);
        cx.notify();
    }

    /// Require search matches to be whole words.
    ///
    /// A match is a whole word when the character immediately before it and
    /// the character immediately after it are not word characters
    /// (`char::is_alphanumeric()` or `_`). The bounds are evaluated on whole
    /// Unicode characters, so a match adjacent to an accented letter is not a
    /// whole word. Studio: one beside a letter of a script with no spaces is.
    ///
    /// The option is off by default and stays in effect across query and case
    /// changes, like [`InputBaseState::set_search_query`]'s case mode. The
    /// built-in search panel toggles it with
    /// [`InputBaseState::search_session`]'s current value, and a custom search
    /// UI can set it through this method.
    pub fn set_search_whole_word(&mut self, whole_word: bool, cx: &mut Context<Self>) {
        if self.search_session.is_whole_word() == whole_word {
            return;
        }
        self.search_session.whole_word = whole_word;
        self.search_session.matcher.set_whole_word(whole_word);
        self.sync_search_matcher();
        if let Some(anchor) = self.search_session.anchor_offset {
            self.search_session.matcher.update_cursor_by_offset(anchor);
        }
        if self.search_session.open {
            self.show_match(cx);
        }
        cx.notify();
    }

    /// End the search: hide the built-in panel and the match highlights. The
    /// query is kept so the next [`InputBaseState::open_search`] resumes it.
    ///
    /// Studio: closed with a match current, the match is what is selected,
    /// so the caret is where the find had come to, as it is in an editor's
    /// find; it stayed where it was before the find opened.
    pub fn close_search(&mut self, cx: &mut Context<Self>) {
        let found = (self.search_session.open && self.search_session.on).then(|| {
            let matcher = &self.search_session.matcher;
            matcher.matched_ranges().get(matcher.current_match_index()).cloned()
        });
        self.search_session.close();
        if let Some(Some(range)) = found {
            self.set_selected_range(range, cx);
        }
        cx.notify();
    }

    /// Studio: the query's match after the selection, or the one before
    /// it, selected and scrolled to, as Sublime Text's Find Next and Find
    /// Previous are, the panel open or not: the matches are found again
    /// in the text as it is now. None with no query or no match.
    pub fn find_from_selection(&mut self, forward: bool, cx: &mut Context<Self>) -> Option<Range<usize>> {
        self.sync_search_matcher();
        let ranges = self.search_session.matcher.matched_ranges();
        if ranges.is_empty() {
            return None;
        }
        let sel = self.selected_range();
        let ix = if forward {
            ranges.iter().position(|r| r.start >= sel.end && *r != sel).unwrap_or(0)
        } else {
            ranges.iter().rposition(|r| r.end <= sel.start && *r != sel).unwrap_or(ranges.len() - 1)
        };
        let range = ranges[ix].clone();
        self.search_session.matcher.set_current_match_index(ix);
        self.set_selected_range(range.clone(), cx);
        self.show_match(cx);
        Some(range)
    }

    pub fn next_search_match(&mut self, cx: &mut Context<Self>) -> Option<Range<usize>> {
        self.sync_search_matcher();
        // Studio: the first step from the caret is to the match it was on
        // already.
        let matcher = &mut self.search_session.matcher;
        let range = if self.search_session.on { matcher.next()? } else { matcher.matched_ranges().get(matcher.current_match_index()).cloned()? };
        self.show_match(cx);
        Some(range)
    }

    pub fn previous_search_match(&mut self, cx: &mut Context<Self>) -> Option<Range<usize>> {
        self.sync_search_matcher();
        let range = self.search_session.matcher.next_back()?;
        self.show_match(cx);
        Some(range)
    }

    /// Replace the current match and move on to the next one. Returns whether
    /// there was a match to replace.
    pub fn replace_current_search_match(
        &mut self,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.is_replaceable() {
            return false;
        }
        self.sync_search_matcher();
        let matcher = &mut self.search_session.matcher;
        let Some(range) = matcher
            .matched_ranges()
            .get(matcher.current_match_index())
            .cloned()
        else {
            return false;
        };
        let replacement = matcher.replacement_for(&range, replacement);
        matcher.begin_replacement();
        let range_utf16 = self.range_to_utf16(&range);
        self.replace_text_in_range_silent(Some(range_utf16), &replacement, window, cx);
        // Studio: the next match after what was put in, which may hold the
        // words itself, round the end.
        let after = range.start + replacement.len();
        let matcher = &mut self.search_session.matcher;
        let next = matcher.matched_ranges().iter().position(|r| r.start >= after).unwrap_or(0);
        matcher.set_current_match_index(next);
        self.show_match(cx);
        true
    }

    /// Replace every match. Returns how many were replaced.
    pub fn replace_all_search_matches(
        &mut self,
        replacement: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        if !self.is_replaceable() {
            return 0;
        }
        self.sync_search_matcher();
        let ranges = self.search_session.matcher.matched_ranges();
        if ranges.is_empty() {
            return 0;
        }
        let mut text = self.text.clone();
        for range in ranges.iter().rev() {
            let with = self.search_session.matcher.replacement_for(range, replacement);
            text.replace(range.clone(), &with);
        }
        self.search_session.matcher.begin_replacement();
        let count = ranges.len();
        self.replace_text_in_range_silent(Some(0..self.text.len()), &text.to_string(), window, cx);
        self.scroll_to(0, Some(MoveDirection::Down), cx);
        count
    }

    /// Keep the matches in step with an edit. A closed search skips the scan:
    /// it copies and searches the whole document, and nothing reads the
    /// matches until the search is resumed or navigated, which sync first.
    pub(super) fn update_search(&mut self, _cx: &mut gpui::App) {
        if !self.search_session.is_active() {
            return;
        }
        self.sync_search_matcher();
    }

    /// Recompute the matches if the text changed since the last scan.
    fn sync_search_matcher(&mut self) {
        self.search_session.matcher.update(&self.text);
    }

    /// An input that is not `searchable` leaves the shortcut to its
    /// ancestors, so a custom search UI can take it.
    pub(super) fn on_action_search(&mut self, _: &Search, _: &mut Window, cx: &mut Context<Self>) {
        if !self.searchable {
            cx.propagate();
            return;
        }
        self.open_search(false, cx);
    }

    pub(super) fn on_action_replace(
        &mut self,
        _: &Replace,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.searchable {
            cx.propagate();
            return;
        }
        self.open_search(true, cx);
    }
}

impl Default for SearchMatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl SearchMatcher {
    pub fn new() -> Self {
        Self {
            text: "".into(),
            query: None,
            regex: false,
            invalid: false,
            matched_ranges: Rc::new(Vec::new()),
            current_match_ix: 0,
            replacing: false,
            whole_word: false,
        }
    }

    /// Update the source text and recompute matches.
    pub fn update(&mut self, text: &Rope) {
        if self.text.eq(text) {
            self.replacing = false;
            return;
        }
        self.text = text.clone();
        self.update_matches();
    }

    pub fn update_query(&mut self, query: &str, case_insensitive: bool) {
        self.set_query(query, SearchOptions { case_insensitive, whole_word: self.whole_word, regex: false });
    }

    /// The query as `options` read it. A regular expression that does not
    /// parse matches nothing and says so (`is_invalid`). (Studio addition.)
    pub fn set_query(&mut self, query: &str, options: SearchOptions) {
        self.whole_word = options.whole_word;
        self.regex = options.regex;
        let pattern = if options.regex { query.to_string() } else { regex::escape(query) };
        let built = (!query.is_empty()).then(|| {
            regex::RegexBuilder::new(&pattern)
                .case_insensitive(options.case_insensitive)
                .multi_line(true)
                .build()
        });
        self.invalid = matches!(built, Some(Err(_)));
        self.query = built.and_then(Result::ok);
        self.update_matches();
    }

    /// The query is a regular expression that does not parse. (Studio
    /// addition.)
    pub fn is_invalid(&self) -> bool {
        self.invalid
    }

    /// What replaces the match at `range`: `replacement` as written, or,
    /// for a regular expression, with `$1` and `${name}` filled from it.
    /// (Studio addition.)
    pub fn replacement_for(&self, range: &Range<usize>, replacement: &str) -> String {
        let Some(query) = self.query.as_ref().filter(|_| self.regex) else {
            return replacement.to_string();
        };
        let text = self.text.to_string();
        match query.captures_at(&text, range.start).filter(|c| c.get(0).is_some_and(|m| m.range() == *range)) {
            Some(caps) => {
                let mut out = String::new();
                caps.expand(replacement, &mut out);
                out
            }
            None => replacement.to_string(),
        }
    }

    /// Require matches to be whole words, filtering the current text again.
    ///
    /// The setting is off by default and stays in effect when
    /// [`SearchMatcher::update_query`] changes the query, so a search UI only
    /// sets it when the user toggles the option. A match is kept when the
    /// characters around it on both sides are not word characters
    /// (`char::is_alphanumeric()` or `_`).
    pub fn set_whole_word(&mut self, whole_word: bool) {
        if self.whole_word == whole_word {
            return;
        }
        self.whole_word = whole_word;
        self.update_matches();
    }

    /// Whether matches must be whole words.
    pub fn is_whole_word(&self) -> bool {
        self.whole_word
    }

    pub fn matched_ranges(&self) -> Rc<Vec<Range<usize>>> {
        self.matched_ranges.clone()
    }

    pub fn current_match_index(&self) -> usize {
        self.current_match_ix
    }

    /// The index of the current match into [`SearchMatcher::matched_ranges`],
    /// `None` while there is no match.
    pub fn current(&self) -> Option<usize> {
        (!self.is_empty()).then_some(self.current_match_ix)
    }

    pub fn len(&self) -> usize {
        self.matched_ranges.len()
    }

    pub fn is_empty(&self) -> bool {
        self.matched_ranges.is_empty()
    }

    /// `2/5`: the current match and the total, `0/0` without matches.
    pub fn label(&self) -> String {
        match self.current() {
            Some(ix) => format!("{}/{}", ix + 1, self.len()),
            None => "0/0".into(),
        }
    }

    fn has_next_without_wrap(&self) -> bool {
        self.current_match_ix < self.matched_ranges.len().saturating_sub(1)
    }

    pub fn update_cursor_by_offset(&mut self, offset: usize) {
        for (ix, range) in self.matched_ranges.iter().enumerate() {
            self.current_match_ix = ix;
            if range.contains(&offset) || range.end >= offset {
                return;
            }
        }
        // Studio: none further on, the first of all, round the end.
        self.current_match_ix = 0;
    }

    /// Preserve the current logical match while a replacement mutates text.
    fn begin_replacement(&mut self) {
        self.replacing = true;
    }

    fn set_current_match_index(&mut self, index: usize) {
        self.current_match_ix = index.min(self.matched_ranges.len().saturating_sub(1));
    }

    fn next_index(&self) -> Option<usize> {
        if self.is_empty() {
            None
        } else if self.has_next_without_wrap() {
            Some(self.current_match_ix + 1)
        } else {
            Some(0)
        }
    }

    fn update_matches(&mut self) {
        let mut ranges = Vec::new();
        if let Some(query) = &self.query {
            let text = self.text.to_string();
            if self.whole_word {
                // A match that fails the boundary check gives way to one
                // that begins inside it.
                let mut from = 0;
                while let Some(found) = query.find_at(&text, from) {
                    let range = found.range();
                    if !range.is_empty() && has_whole_word_boundaries(&text, &range) {
                        from = range.end;
                        ranges.push(range);
                    } else {
                        let Some(next) = text[range.start..].chars().next() else { break };
                        from = range.start + next.len_utf8();
                    }
                }
            } else {
                ranges.extend(query.find_iter(&text).map(|found| found.range()).filter(|range| !range.is_empty()));
            }
        }
        self.matched_ranges = Rc::new(ranges);
        if !self.replacing || self.is_empty() {
            self.current_match_ix = 0;
        } else {
            self.current_match_ix = self.current_match_ix.min(self.len() - 1);
        }
        self.replacing = false;
    }
}

/// Whether no word goes on over either edge of a match. Between characters of
/// a script with no spaces nothing says where one ends, and `世界` is found in
/// `新世界`; nor does a word go on from a sign the query begins with. (Studio.)
pub(super) fn has_whole_word_boundaries(text: &str, range: &Range<usize>) -> bool {
    let on = |a: Option<char>, b: Option<char>| a.is_some_and(is_word_character) && b.is_some_and(is_word_character);
    let found = &text[range.clone()];
    !on(text[..range.start].chars().next_back(), found.chars().next()) && !on(found.chars().next_back(), text[range.end..].chars().next())
}

fn is_word_character(character: char) -> bool {
    (character.is_alphanumeric() || character == '_') && !crate::words::unspaced(character)
}

impl Iterator for SearchMatcher {
    type Item = Range<usize>;

    fn next(&mut self) -> Option<Self::Item> {
        let ix = self.next_index()?;
        self.current_match_ix = ix;
        self.matched_ranges.get(ix).cloned()
    }
}

impl DoubleEndedIterator for SearchMatcher {
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.is_empty() {
            return None;
        }
        if self.current_match_ix == 0 {
            self.current_match_ix = self.len();
        }
        self.current_match_ix -= 1;
        self.matched_ranges.get(self.current_match_ix).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_navigates_and_preserves_replacement_position() {
        let mut matcher = SearchMatcher::new();
        matcher.update(&Rope::from("foo FOO foo"));
        matcher.update_query("foo", true);
        assert_eq!(&*matcher.matched_ranges(), &[0..3, 4..7, 8..11]);
        assert_eq!(matcher.next(), Some(4..7));
        assert_eq!(matcher.next_back(), Some(0..3));

        matcher.set_current_match_index(2);
        matcher.begin_replacement();
        matcher.update(&Rope::from("foo FOO bar"));
        assert_eq!(matcher.current_match_index(), 1);
    }

    #[test]
    fn a_find_begins_at_the_caret_and_goes_round() {
        let mut matcher = SearchMatcher::new();
        matcher.update(&Rope::from("foo a foo b"));
        matcher.update_query("foo", true);
        matcher.update_cursor_by_offset(4);
        assert_eq!(matcher.current_match_index(), 1);
        matcher.update_cursor_by_offset(10);
        assert_eq!(matcher.current_match_index(), 0);
    }

    #[test]
    fn a_match_stands_in_the_upper_part() {
        assert_eq!(jump(3000., 3020., 0., 1000.), Some(2750.));
        assert_eq!(jump(970., 990., 0., 1000.), Some(720.));
        assert_eq!(jump(500., 520., 0., 1000.), None);
        assert_eq!(jump(100., 120., 900., 1000.), Some(0.));
    }

    #[test]
    fn next_wraps_to_start() {
        let mut matcher = SearchMatcher::new();
        matcher.update(&Rope::from(".....aaaaa.....aaaaa.....aaaaa"));
        matcher.update_query("aaaaa", false);
        matcher.set_current_match_index(2);
        assert_eq!(matcher.next(), Some(5..10));
    }

    #[test]
    fn a_query_set_without_the_panel_keeps_the_session_active_until_closed() {
        let mut session = SearchSession::default();
        assert!(!session.is_active());

        session.open(false, true);
        assert!(session.is_active());
        session.close();
        assert!(!session.is_active());

        // A custom search UI never opens the panel; setting a query is what
        // turns the match highlights on, and closing turns them off again.
        session.activate();
        assert!(session.is_active());
        assert!(!session.open);
        session.close();
        assert!(!session.is_active());
    }

    #[test]
    fn identical_query_keeps_the_current_match() {
        let mut session = SearchSession::default();
        session.update_query("foo", true);
        session.matcher.update(&Rope::from("foo bar foo baz foo"));
        session.matcher.update_cursor_by_offset(12);
        assert_eq!(session.matcher.current_match_index(), 2);

        // Reopening Find and the styled search panel's initial query echo both
        // update the session with the same query. Neither should reset the
        // previously active occurrence.
        session.update_query("foo", true);

        assert_eq!(session.matcher.current_match_index(), 2);
        assert_eq!(session.matcher.label(), "3/3");
    }

    #[test]
    fn replacement_keeps_current_match_index_on_next_match() {
        let mut matcher = SearchMatcher::new();
        matcher.update(&Rope::from("foo foo foo"));
        matcher.update_query("foo", true);
        assert_eq!(matcher.label(), "1/3");

        assert!(matcher.has_next_without_wrap());
        matcher.begin_replacement();
        matcher.update(&Rope::from("bar foo foo"));
        assert_eq!(matcher.current_match_index(), 0);
        assert_eq!(matcher.matched_ranges()[0], 4..7);
        assert_eq!(matcher.label(), "1/2");

        matcher.set_current_match_index(1);
        assert!(!matcher.has_next_without_wrap());
        matcher.set_current_match_index(0);
        matcher.begin_replacement();
        matcher.update(&Rope::from("bar foo bar"));
        assert_eq!(matcher.current_match_index(), 0);
        assert_eq!(matcher.matched_ranges()[0], 4..7);
        assert_eq!(matcher.label(), "1/1");
    }

    #[test]
    fn update_matches_clamps_current_match_index_while_replacing() {
        let mut matcher = SearchMatcher::new();
        matcher.update(&Rope::from("foo foo foo"));
        matcher.update_query("foo", true);
        matcher.set_current_match_index(2);
        matcher.begin_replacement();

        matcher.update(&Rope::from("foo xoo foo"));

        assert_eq!(matcher.len(), 2);
        assert_eq!(matcher.current_match_index(), 1);
        assert_eq!(matcher.label(), "2/2");
    }

    fn whole_word_ranges(text: &str, query: &str) -> Vec<Range<usize>> {
        let mut matcher = SearchMatcher::new();
        matcher.update(&Rope::from(text));
        matcher.update_query(query, false);
        matcher.set_whole_word(true);
        matcher.matched_ranges().as_ref().clone()
    }

    #[test]
    fn whole_word_filters_ascii_separators_digits_and_underscores() {
        assert_eq!(whole_word_ranges("cat catalog", "cat"), vec![0..3]);
        assert_eq!(whole_word_ranges("catalog cat", "cat"), vec![8..11]);
        assert_eq!(whole_word_ranges("cat, cat.", "cat"), vec![0..3, 5..8]);
        assert_eq!(whole_word_ranges("cat_2 cat2 cat", "cat"), vec![11..14]);
        assert_eq!(whole_word_ranges("2cat cat3 cat", "cat"), vec![10..13]);
    }

    #[test]
    fn whole_word_checks_whole_unicode_characters_on_both_sides() {
        let text = "caté écat cat 猫cat cat猫 cat";
        // Studio: beside a script with no spaces a word ends.
        assert_eq!(whole_word_ranges(text, "cat"), vec![12..15, 19..22, 23..26, 30..33]);
        assert_eq!(whole_word_ranges("猫 猫猫 猫", "猫"), vec![0..3, 4..7, 7..10, 11..14]);
    }

    #[test]
    fn whole_word_keeps_later_valid_overlapping_match() {
        // "a-a" overlaps itself. The first occurrence ends inside a word,
        // but the second is a whole word; filtering only the
        // non-overlapping scan would miss it.
        assert_eq!(whole_word_ranges("a-a-ab a-a-a b", "a-a"), vec![0..3, 7..10]);
        assert_eq!(whole_word_ranges("xa-a-a", "a-a"), vec![3..6]);
    }

    /// (Studio addition.)
    #[test]
    fn whole_words_regex_and_case() {
        let opts = |case_insensitive, whole_word, regex| SearchOptions { case_insensitive, whole_word, regex };
        let mut matcher = SearchMatcher::new();
        matcher.update(&Rope::from("cat catalog Cat cat_x é É"));
        matcher.set_query("cat", opts(true, true, false));
        assert_eq!(&*matcher.matched_ranges(), &[0..3, 12..15]);
        matcher.set_query("cat", opts(false, false, false));
        assert_eq!(matcher.len(), 3);
        matcher.update(&Rope::from("世界很大 world世界 新世界 worlds"));
        matcher.set_query("世界", opts(true, true, false));
        assert_eq!(matcher.len(), 3);
        matcher.set_query("world", opts(true, true, false));
        assert_eq!(matcher.len(), 1);
        matcher.update(&Rope::from("cat catalog Cat cat_x é É"));
        matcher.set_query("é", opts(true, false, false));
        assert_eq!(matcher.len(), 2);
        matcher.set_query("c(a)t", opts(false, false, true));
        assert_eq!(matcher.len(), 3);
        assert_eq!(matcher.replacement_for(&(4..7), "[$1]"), "[a]");
        matcher.set_query("c(", opts(false, false, true));
        assert!(matcher.is_invalid() && matcher.is_empty());
        matcher.set_query("c(", opts(false, false, false));
        assert!(!matcher.is_invalid());
        matcher.set_query("x*", opts(false, false, true));
        assert_eq!(&*matcher.matched_ranges(), &[20..21]);
    }

    #[test]
    fn whole_word_persists_across_query_edits_and_combines_with_case_mode() {
        let text = "Cat cat CAT catalog";
        let mut matcher = SearchMatcher::new();
        matcher.update(&Rope::from(text));
        matcher.update_query("cat", true);
        assert_eq!(matcher.len(), 4);
        matcher.set_whole_word(true);
        assert!(matcher.is_whole_word());
        assert_eq!(matcher.matched_ranges().as_ref(), &[0..3, 4..7, 8..11]);

        matcher.update_query("Cat", false);
        assert!(matcher.is_whole_word());
        assert_eq!(matcher.matched_ranges().as_ref(), &[0..3]);

        matcher.update_query("cat", true);
        assert_eq!(matcher.matched_ranges().as_ref(), &[0..3, 4..7, 8..11]);

        matcher.set_whole_word(false);
        assert_eq!(
            matcher.matched_ranges().as_ref(),
            &[0..3, 4..7, 8..11, 12..15]
        );
    }
}
