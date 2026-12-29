//! Studio: words found in a text view. The application holds one
//! [`TextFind`] and hands it to the view (`TextView::find`); each run of
//! text paints its matches as it paints itself, numbered in the order
//! the document is painted, the current one stronger, and says where the
//! current one stands so the application can bring it into view.

use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
};

use gpui::{Bounds, Pixels, Point, SharedString, TextLayout};

/// The ground of a match, and of the one the find stands on: `file-view`'s `sight.rs` has the same two. (Studio addition.)
pub const FOUND: u32 = 0xffc7_004e;
pub const FOUND_HERE: u32 = 0xff7b_0291;

#[derive(Default)]
struct Inner {
    /// The words, as typed; empty finds nothing.
    query: RefCell<String>,
    case_sensitive: Cell<bool>,
    /// Which match is the current one, by its number.
    current: Cell<usize>,
    /// Matches painted so far in this frame, and in the last one whole.
    seen: Cell<usize>,
    count: Cell<usize>,
    /// Where the current match was painted, with its number.
    current_at: Cell<Option<(usize, Bounds<Pixels>)>>,
    /// The words the last whole frame looked for. (Studio addition.)
    painted: RefCell<Option<(String, bool)>>,
    /// The current match is still to be brought into view sideways, where a
    /// table wider than its room holds it. (Studio addition.)
    aside: Cell<bool>,
    /// The application numbers the matches itself, over several views: the current one is the one it says, or none here. (Studio addition.)
    told: Cell<Option<Option<usize>>>,
    /// Where every match was painted, with its number and whether it was in sight, in this frame and in the last one whole. (Studio addition.)
    spots: RefCell<Vec<(usize, Bounds<Pixels>, bool)>>,
    last_spots: RefCell<Vec<(usize, Bounds<Pixels>, bool)>>,
}

/// What a text view finds, shared between the application and the view.
#[derive(Clone, Default)]
pub struct TextFind(Rc<Inner>);

impl TextFind {
    pub fn new() -> Self {
        Self::default()
    }

    /// The words to find. A change goes back to the first match.
    pub fn set_query(&self, query: &str, case_sensitive: bool) {
        if *self.0.query.borrow() != query || self.0.case_sensitive.get() != case_sensitive {
            *self.0.query.borrow_mut() = query.to_string();
            self.0.case_sensitive.set(case_sensitive);
            self.0.current.set(0);
            self.0.current_at.set(None);
            self.0.aside.set(true);
        }
    }

    /// Whether the view has painted whole since these words were asked for,
    /// so that a count of none is an answer. (Studio addition.)
    pub fn painted(&self) -> bool {
        self.0.painted.borrow().as_ref().is_some_and(|(query, case)| *query == *self.0.query.borrow() && *case == self.0.case_sensitive.get())
    }

    /// Where the current match stands, once, while it is still to be brought
    /// into view sideways: asked by the table that has just painted it.
    /// (Studio addition.)
    pub(crate) fn take_aside(&self, table: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
        let at = self.current_bounds().filter(|at| self.0.aside.get() && at.top() >= table.top() && at.bottom() <= table.bottom())?;
        self.0.aside.set(false);
        Some(at)
    }

    /// The match of this view the application stands on, by its number, or none of this view's: for an application that finds in several views at once and numbers their matches itself (`rendered_runs`). It stays as it is told whatever the view paints. (Studio addition.)
    pub fn stand_on(&self, current: Option<usize>) {
        if self.0.told.replace(Some(current)) != Some(current) {
            self.0.current_at.set(None);
            self.0.aside.set(current.is_some());
        }
        self.0.current.set(current.unwrap_or(0));
    }

    /// Whether the match of this number is the current one.
    fn on(&self, ix: usize) -> bool {
        match self.0.told.get() {
            Some(told) => told == Some(ix),
            None => ix == self.current(),
        }
    }

    /// Where each match was painted in the last whole frame, with its number, the first line of one that is broken, and whether whatever cuts it off left any of it in sight. (Studio addition.)
    pub fn spots(&self) -> Vec<(usize, Bounds<Pixels>, bool)> {
        self.0.last_spots.borrow().clone()
    }

    pub fn query(&self) -> String {
        self.0.query.borrow().clone()
    }

    pub fn case_sensitive(&self) -> bool {
        self.0.case_sensitive.get()
    }

    /// How many matches the view painted when it last painted whole.
    pub fn count(&self) -> usize {
        self.0.count.get()
    }

    pub fn current(&self) -> usize {
        self.0.current.get()
    }

    /// To the next match, or the one before, round the ends.
    pub fn step(&self, by: i64) {
        let n = self.count() as i64;
        if n > 0 {
            self.0.current.set(((self.current() as i64 + by).rem_euclid(n)) as usize);
            self.0.aside.set(true);
        }
    }

    /// Where the current match was last painted, once it has been.
    pub fn current_bounds(&self) -> Option<Bounds<Pixels>> {
        self.0.current_at.get().filter(|(ix, _)| self.on(*ix)).map(|(_, b)| b)
    }

    pub(crate) fn begin_frame(&self) {
        self.0.seen.set(0);
        self.0.spots.borrow_mut().clear();
    }

    /// The matches so far in this frame, and those of blocks left out of it (`blocks.rs`). (Studio addition.)
    pub(crate) fn seen(&self) -> usize {
        self.0.seen.get()
    }

    pub(crate) fn pass(&self, n: usize) {
        self.0.seen.set(self.0.seen.get() + n);
    }

    pub(crate) fn end_frame(&self) {
        self.0.count.set(self.0.seen.get());
        *self.0.painted.borrow_mut() = Some((self.query(), self.case_sensitive()));
        std::mem::swap(&mut *self.0.spots.borrow_mut(), &mut *self.0.last_spots.borrow_mut());
        if self.0.told.get().is_none() && self.current() >= self.count() {
            self.0.current.set(0);
        }
    }

    /// The matches in one run of text, as byte ranges of it, each with
    /// its number and whether it is the current one.
    pub(crate) fn take_matches(&self, text: &str) -> Vec<(Range<usize>, usize, bool)> {
        let query = self.0.query.borrow();
        let ranges = find_in(text, &query, self.0.case_sensitive.get());
        ranges
            .into_iter()
            .map(|range| {
                let ix = self.0.seen.get();
                self.0.seen.set(ix + 1);
                (range, ix, self.on(ix))
            })
            .collect()
    }

    /// The matches in one run of text, counted by nobody: for its layout. (Studio addition.)
    pub(crate) fn ranges(&self, text: &str) -> Vec<Range<usize>> {
        find_in(text, &self.0.query.borrow(), self.0.case_sensitive.get())
    }

    pub(crate) fn painted_match(&self, ix: usize, bounds: Bounds<Pixels>, seen: bool) {
        self.0.spots.borrow_mut().push((ix, bounds, seen));
    }

    pub(crate) fn painted_current(&self, ix: usize, bounds: Bounds<Pixels>) {
        self.0.current_at.set(Some((ix, bounds)));
    }
}

/// Words with a wavy line under them, each in its ink, wherever they stand whole in the view and are not code: what a check of the writing found. The application holds one and hands it to the view (`TextView::waves`). (Studio addition.)
#[derive(Clone, Default)]
pub struct TextWaves(Rc<RefCell<Vec<(String, gpui::Hsla)>>>);

impl TextWaves {
    /// The words to mark. True where they are others than before.
    pub fn set(&self, words: Vec<(String, gpui::Hsla)>) -> bool {
        let changed = *self.0.borrow() != words;
        if changed {
            *self.0.borrow_mut() = words;
        }
        changed
    }

    pub(crate) fn in_text(&self, text: &str) -> Vec<(Range<usize>, gpui::Hsla)> {
        self.0.borrow().iter().flat_map(|(word, ink)| whole(text, word).into_iter().map(|r| (r, *ink))).collect()
    }
}

/// Where `word` stands in `text` with no letter against it.
fn whole(text: &str, word: &str) -> Vec<Range<usize>> {
    let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    find_in(text, word, true).into_iter().filter(|r| !letter(text[..r.start].chars().next_back()) && !letter(text[r.end..].chars().next())).collect()
}

/// Studio: where a text view's headings were painted, in the order the
/// document paints them, each with its level. The application holds one
/// (`TextView::headings`) and reads it after a frame: an outline of the
/// document goes to a heading by where it stands.
#[derive(Clone, Default)]
pub struct HeadingSpots(Rc<SpotsInner>);

#[derive(Default)]
struct SpotsInner {
    now: RefCell<Vec<(u8, Bounds<Pixels>)>>,
    last: RefCell<Vec<(u8, Bounds<Pixels>)>>,
}

impl HeadingSpots {
    pub fn new() -> Self {
        Self::default()
    }

    /// Each heading's level and bounds, as the last whole frame painted
    /// them.
    pub fn spots(&self) -> Vec<(u8, Bounds<Pixels>)> {
        self.0.last.borrow().clone()
    }

    pub(crate) fn begin_frame(&self) {
        self.0.now.borrow_mut().clear();
    }

    pub(crate) fn painted(&self, level: u8, bounds: Bounds<Pixels>) {
        self.0.now.borrow_mut().push((level, bounds));
    }

    /// How many this frame has, and those since it had `n` (`blocks.rs`). (Studio addition.)
    pub(crate) fn painted_so_far(&self) -> usize {
        self.0.now.borrow().len()
    }

    pub(crate) fn painted_since(&self, n: usize) -> Vec<(u8, Bounds<Pixels>)> {
        self.0.now.borrow().get(n..).map(<[_]>::to_vec).unwrap_or_default()
    }

    pub(crate) fn end_frame(&self) {
        let now = std::mem::take(&mut *self.0.now.borrow_mut());
        *self.0.last.borrow_mut() = now;
    }
}

/// The room around inline code, which is no part of the words (`style.rs`).
fn is_pad(c: char) -> bool {
    c == super::style::CODE_PAD || c == super::style::EDGE_PAD
}

/// A text as a find reads it: without regard to case unless `case_sensitive`, and with nothing where inline code's plate has its room, so words with code among them are found as they are read. With the place in `text` of each byte of it, where that is not the same. (Studio addition.)
fn folded(text: &str, case_sensitive: bool) -> (String, Option<Vec<usize>>) {
    if text.is_ascii() {
        return (if case_sensitive { text.to_string() } else { text.to_ascii_lowercase() }, None);
    }
    let (mut out, mut at, mut moved) = (String::with_capacity(text.len()), Vec::with_capacity(text.len() + 1), false);
    for (ix, c) in text.char_indices() {
        if is_pad(c) {
            moved = true;
            continue;
        }
        let from = out.len();
        if case_sensitive { out.push(c) } else { out.extend(c.to_lowercase()) }
        // A letter that is another length in lower case moves all after it.
        moved |= out.len() - from != c.len_utf8();
        at.extend(std::iter::repeat_n(ix, out.len() - from));
    }
    at.push(text.len());
    (out, moved.then_some(at))
}

/// A text folded as the views fold it to find words in it, for an application that counts the matches of a text it has not drawn (`rendered_runs`). (Studio addition.)
pub fn find_folded(text: &str) -> String {
    folded(text, false).0
}

/// Where `query` stands in `text`, case folded unless `case_sensitive`.
fn find_in(text: &str, query: &str, case_sensitive: bool) -> Vec<Range<usize>> {
    let needle = folded(query, case_sensitive).0;
    if needle.is_empty() {
        return Vec::new();
    }
    let (hay, at) = folded(text, case_sensitive);
    let place = |start: usize| -> Range<usize> {
        let end = start + needle.len();
        match &at {
            None => start..end,
            // To the end of its last letter, short of the room after it.
            Some(at) => {
                let last = at[end - 1];
                at[start]..last + text[last..].chars().next().map_or(0, char::len_utf8)
            }
        }
    };
    hay.match_indices(needle.as_str()).map(|(start, _)| place(start)).collect()
}

/// Studio: the text views drawn inside a view the window keeps from one
/// frame to the next (`AnyView::cached`). A text view takes part in the
/// window's selection by registering as it paints, and one that does not
/// register in a frame is taken for gone: in a frame drawn from the cache
/// nothing in it paints, so the application, which holds one of these
/// and hands it to each view (`TextView::kept`), keeps them registered
/// where they were (`keep`).
#[derive(Clone, Default)]
pub struct KeptViews(Rc<RefCell<Vec<gpui::WeakEntity<super::TextViewState>>>>);

impl KeptViews {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn note(&self, state: &gpui::Entity<super::TextViewState>) {
        let mut views = self.0.borrow_mut();
        views.retain(|v| v.upgrade().is_some());
        if !views.iter().any(|v| v.entity_id() == state.entity_id()) {
            views.push(state.downgrade());
        }
    }

    /// Every view selected whole. (Studio addition.)
    pub fn select_all(&self, cx: &mut gpui::App) {
        let views: Vec<_> = self.0.borrow().iter().filter_map(|v| v.upgrade()).collect();
        for view in views {
            view.update(cx, |view, cx| view.select_all(cx));
        }
    }

    /// For a frame the views are drawn from the cache in. The selection
    /// keeps their places by itself now, so there is nothing to do; the call
    /// stays for the products that make it.
    pub fn keep(&self, _: &mut gpui::Window, _: &mut gpui::App) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wave_is_under_whole_words() {
        assert_eq!(whole("teh cat, tehn (teh)", "teh"), vec![0..3, 15..18]);
        assert!(whole("tehn", "teh").is_empty());
    }

    /// A count of none is an answer once a frame has looked for the words,
    /// and a match is brought into a wide table's view once.
    #[test]
    fn a_frame_answers_for_the_words_it_looked_for() {
        let find = TextFind::new();
        find.set_query("cat", false);
        assert!(!find.painted());
        let frame = |text: &str| {
            find.begin_frame();
            for (_, ix, current) in find.take_matches(text) {
                if current {
                    find.painted_current(ix, Bounds::new(gpui::point(gpui::px(500.), gpui::px(10.)), gpui::size(gpui::px(20.), gpui::px(10.))));
                }
            }
            find.end_frame();
        };
        frame("no such word");
        assert!(find.painted() && find.count() == 0);
        find.set_query("word", false);
        assert!(!find.painted());
        frame("no such word");
        let table = Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), gpui::size(gpui::px(100.), gpui::px(50.)));
        assert!(find.take_aside(table).is_some() && find.take_aside(table).is_none());
    }

    /// Inline code's room is passed over, a letter longer in lower case than as written moves nothing, and the ranges are the text's own.
    #[test]
    fn words_are_found_through_code_and_odd_letters() {
        let pads = crate::text::style::CODE_PADS;
        let text = format!("Run {pads}cargo test{pads} now");
        let found = |query: &str| find_in(&text, query, false).into_iter().map(|r| text[r].to_string()).collect::<Vec<_>>();
        assert_eq!(found("cargo test"), ["cargo test"]);
        assert_eq!(found("run cargo"), [format!("Run {pads}cargo")]);
        assert_eq!(found("test now"), [format!("test{pads} now")]);
        let odd = "İstanbul, istanbul ẞ";
        assert_eq!(find_in(odd, "stanbul", false).into_iter().map(|r| &odd[r]).collect::<Vec<_>>(), ["stanbul", "stanbul"]);
        assert_eq!(find_folded(&text), "run cargo test now");
    }

    /// Numbered by the application, a view stands where it is told and on nothing of its own where the current match is another view's.
    #[test]
    fn an_application_says_which_match_is_the_current_one() {
        let find = TextFind::new();
        find.set_query("a", false);
        let frame = |text: &str| {
            find.begin_frame();
            let on: Vec<usize> = find.take_matches(text).into_iter().filter(|m| m.2).map(|m| m.1).collect();
            find.end_frame();
            on
        };
        find.stand_on(None);
        assert!(frame("a a a").is_empty() && find.count() == 3);
        find.stand_on(Some(2));
        // A text not read yet paints nothing, and the place stays told.
        assert!(frame("").is_empty());
        assert_eq!(frame("a a a"), [2]);
    }

    #[test]
    fn finds_in_order_and_steps_round() {
        assert_eq!(find_in("Cat cat CAT", "cat", false), vec![0..3, 4..7, 8..11]);
        assert_eq!(find_in("Cat cat CAT", "cat", true), vec![4..7]);
        assert!(find_in("anything", "", false).is_empty());
        let find = TextFind::new();
        find.set_query("a", false);
        find.begin_frame();
        assert_eq!(find.take_matches("a b a").iter().map(|m| (m.1, m.2)).collect::<Vec<_>>(), vec![(0, true), (1, false)]);
        assert_eq!(find.take_matches("a").len(), 1);
        find.end_frame();
        assert_eq!(find.count(), 3);
        find.step(-1);
        assert_eq!(find.current(), 2);
        find.step(1);
        assert_eq!(find.current(), 0);
    }
}


/// Where a view painted its runs of text, for the letter under a point
/// (Studio addition): each run's bounds, its layout and its text, in the
/// order the document paints them, as the last whole frame painted them.
/// The application holds one and hands it to the view
/// (`TextView::hits`).
#[derive(Clone, Default)]
pub struct TextHits(Rc<HitsInner>);

#[derive(Default)]
struct HitsInner {
    now: RefCell<Vec<(Bounds<Pixels>, TextLayout, SharedString)>>,
    last: RefCell<Vec<(Bounds<Pixels>, TextLayout, SharedString)>>,
}

/// The letter under a point: the run of text it is in, its byte in that
/// run, and the text of every run painted before it, a line each.
pub struct TextAt {
    pub text: SharedString,
    pub index: usize,
    pub before: String,
}

impl TextHits {
    pub fn new() -> Self {
        Self::default()
    }

    /// The letter under `point`, in the window's coordinates: in the run
    /// whose bounds hold it, else the run nearest it up or down.
    pub fn at(&self, point: Point<Pixels>) -> Option<TextAt> {
        let last = self.0.last.borrow();
        let far = |b: &Bounds<Pixels>| if point.y < b.top() { b.top() - point.y } else if point.y > b.bottom() { point.y - b.bottom() } else { Pixels::ZERO };
        let ix = last.iter().position(|(b, _, _)| b.contains(&point)).or_else(|| (0..last.len()).min_by(|a, b| far(&last[*a].0).partial_cmp(&far(&last[*b].0)).unwrap_or(std::cmp::Ordering::Equal)))?;
        let (_, layout, text) = &last[ix];
        let mut index = match layout.index_for_position(point) {
            Ok(i) | Err(i) => i,
        }
        .min(text.len());
        while index > 0 && !text.is_char_boundary(index) {
            index -= 1;
        }
        let before = last[..ix].iter().map(|(_, _, t)| t.as_ref()).collect::<Vec<_>>().join("\n");
        Some(TextAt { text: text.clone(), index, before })
    }

    pub(crate) fn begin_frame(&self) {
        self.0.now.borrow_mut().clear();
    }

    pub(crate) fn painted(&self, bounds: Bounds<Pixels>, layout: TextLayout, text: SharedString) {
        self.0.now.borrow_mut().push((bounds, layout, text));
    }

    /// The frame's runs become the last frame's, and the list they were
    /// in is the next frame's to fill, its room kept.
    pub(crate) fn end_frame(&self) {
        std::mem::swap(&mut *self.0.now.borrow_mut(), &mut *self.0.last.borrow_mut());
    }
}
