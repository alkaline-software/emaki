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
        self.0.current_at.get().filter(|(ix, _)| *ix == self.current()).map(|(_, b)| b)
    }

    pub(crate) fn begin_frame(&self) {
        self.0.seen.set(0);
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
        if self.current() >= self.count() {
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
                (range, ix, ix == self.current())
            })
            .collect()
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

/// Where `query` stands in `text`, case folded unless `case_sensitive`.
/// Folding that changes a text's length in bytes falls back to the case
/// as written, so the ranges stay the text's own.
fn find_in(text: &str, query: &str, case_sensitive: bool) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    let (hay, needle) = if case_sensitive {
        (text.to_string(), query.to_string())
    } else {
        let (h, n) = (text.to_lowercase(), query.to_lowercase());
        if h.len() == text.len() && n.len() == query.len() { (h, n) } else { (text.to_string(), query.to_string()) }
    };
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = hay[from..].find(&needle) {
        let start = from + at;
        out.push(start..start + needle.len());
        from = start + needle.len().max(1);
        if from > hay.len() {
            break;
        }
    }
    out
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

    /// For a frame the views are drawn from the cache in.
    pub fn keep(&self, window: &mut gpui::Window, cx: &mut gpui::App) {
        let views: Vec<_> = self.0.borrow().iter().filter_map(|v| v.upgrade()).collect();
        for view in views {
            let adapter = view.read(cx).selection_adapter.clone();
            adapter.keep(window, cx);
        }
    }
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
