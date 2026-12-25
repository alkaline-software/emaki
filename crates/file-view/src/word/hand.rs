//! What the pointer takes on a page beside a place for the caret: words and
//! paragraphs a drag goes over whole, the margin that chooses lines, a
//! table's rows, columns and borders, and what is chosen, carried elsewhere.

use wordcraft_doc::{Block, Path as At, StoryRef};
use wordcraft_engine::cmd::table_resize::{self, ResizeTarget};
use wordcraft_engine::Selection;
use wordcraft_geom::Rect;
use wordcraft_layout::Placed;

use super::cells::{over, Cells, WHOLE};
use super::*;

/// How near a table's border the pointer is to take it, in points of the
/// window.
const NEAR: f32 = 3.;
/// How far left of the words the margin that chooses lines begins.
const BESIDE: f32 = 6.;
/// How far left of a table a press chooses its rows, and how far over it
/// its columns.
const LEFT_OF: f32 = 24.;
const OVER: f32 = 6.;

/// What a drag goes on by.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Unit {
    Word,
    Sentence,
    Line,
    Paragraph,
    All,
}

/// What is held with the button down.
#[derive(Default)]
pub(super) struct Hand {
    /// What a drag goes on by, where it is more than a letter.
    by: Option<By>,
    carry: Option<Carry>,
    edge: Option<Held>,
    /// Where a drag over words began, whatever its choice has grown to.
    began: Option<Pos>,
}

impl Hand {
    /// Where the drag began, which is where the choice begins at its first step.
    pub(super) fn began(&mut self, anchor: &Pos) -> Pos {
        self.began.get_or_insert_with(|| anchor.clone()).clone()
    }

    /// Whether a drag goes on where the pointer does.
    pub(super) fn holds(&self) -> bool {
        self.carry.is_some() || self.edge.is_some()
    }
}

enum By {
    /// Words, lines or paragraphs, and what was first chosen.
    Unit(Unit, Pos, Pos),
    /// A table's rows or columns, and the first.
    Rows(StoryRef, At, usize),
    Columns(StoryRef, At, usize),
}

/// What is chosen, on its way to another place.
struct Carry {
    down: MouseDownEvent,
    /// Where it would go, once it has been moved at all.
    to: Option<Pos>,
    page: usize,
    copies: bool,
}

/// A table's border, taken on a page at a point and carried to another.
struct Held {
    target: ResizeTarget,
    page: usize,
    from: (f32, f32),
    at: (f32, f32),
    keys: Modifiers,
}

/// What stands under the pointer beside words.
enum Under {
    Edge(ResizeTarget),
    Row(At, usize),
    Column(At, usize),
    Lines,
}

/// The cells of a story's tables on a page: the table, the row, the cell and
/// where it stands.
fn cells_on(layout: &DocLayout, page: usize, of: StoryRef) -> impl Iterator<Item = (&At, usize, usize, &Rect)> {
    layout.pages.get(page).into_iter().flat_map(|p| p.items.iter().chain(&p.header).chain(&p.footer)).filter_map(move |it| match it {
        Placed::Cell { rect, covered: false, table, row, cell, story } if *story == of => Some((table, *row, *cell, rect)),
        _ => None,
    })
}

/// Of so many stretches, the one a place is in, or the nearest.
fn nearest(at: f32, all: impl Iterator<Item = (usize, f32, f32)>) -> Option<usize> {
    let far = |(_, from, to): &(usize, f32, f32)| (from - at).max(at - to).max(0.);
    all.min_by(|a, b| far(a).total_cmp(&far(b))).map(|n| n.0)
}

impl WordPane {
    /// The story whose tables and margin the pointer takes: the header
    /// written in, else the text.
    fn story_here(&mut self) -> StoryRef {
        if self.in_header() { self.session.sel.focus.story } else { StoryRef::Body }
    }

    fn under(&mut self, page: usize, x: f32, y: f32) -> Option<Under> {
        if self.session.painter.is_some() {
            return None;
        }
        let story = self.story_here();
        let layout = self.session.layout();
        let zoom = self.zoom(&layout);
        if layout.object_at_in(page, x, y, 0., story).is_some() {
            return None;
        }
        let doc = &self.session.doc;
        let target = table_resize::resize_target(&layout, doc, page, x, y, NEAR / zoom);
        if let Some(target) = target.filter(|t| t.story == story && t.edge != table_resize::Edge::Corner) {
            return Some(Under::Edge(target));
        }
        // Of a table in another, the one within.
        let deepest = |a: &(&At, usize), b: &(&At, usize)| a.0.0.len().cmp(&b.0.0.len());
        let beside = |r: &Rect| x < r.x && x >= r.x - LEFT_OF && y >= r.y && y <= r.y + r.h;
        if let Some((table, row)) = cells_on(&layout, page, story).filter(|c| c.2 == 0 && beside(c.3)).map(|c| (c.0, c.1)).max_by(deepest) {
            return Some(Under::Row(table.clone(), row));
        }
        let over = |r: &Rect| x >= r.x && x <= r.x + r.w && y < r.y && y >= r.y - OVER;
        if let Some((table, cell)) = cells_on(&layout, page, story).filter(|c| c.1 == 0 && over(c.3)).map(|c| (c.0, c.2)).max_by(deepest) {
            return Some(Under::Column(table.clone(), cell));
        }
        let body = layout.pages.get(page)?.body;
        (story == StoryRef::Body && x < body.x - BESIDE && y >= body.y && y <= body.y + body.h).then_some(Under::Lines)
    }

    /// What the pointer says where it takes one of these.
    pub(super) fn hand_cursor(&mut self, page: usize, x: f32, y: f32) -> Option<Cursor> {
        if let Some(carry) = &self.hand.carry {
            return Some(if carry.copies { Cursor::Copy } else { Cursor::Grabbing });
        }
        let of = |t: &ResizeTarget| if matches!(t.edge, table_resize::Edge::Row(_)) { Cursor::RowHeight } else { Cursor::ColumnWidth };
        if let Some(held) = &self.hand.edge {
            return Some(of(&held.target));
        }
        match self.under(page, x, y) {
            Some(Under::Edge(t)) => Some(of(&t)),
            Some(Under::Row(..)) => Some(Cursor::Row),
            Some(Under::Column(..)) => Some(Cursor::Column),
            Some(Under::Lines) => Some(Cursor::Line),
            None => self.on_chosen(page, x, y).then_some(Cursor::Arrow),
        }
    }

    /// Whether a point of a page is on words that are chosen. The paragraph
    /// there alone is measured, however much is chosen.
    fn on_chosen(&mut self, page: usize, x: f32, y: f32) -> bool {
        let (a, b) = self.session.sel.ordered();
        if a == b || self.session.math.is_some() || self.cells().is_some() || self.here().is_some_and(tools::Here::drawn) {
            return false;
        }
        let layout = self.session.layout();
        let Some(at) = layout.hit(page, x, y, a.story) else { return false };
        let end = self.session.doc.para_at(&at).map_or(0, |p| p.len());
        let (from, to) = (Pos { off: 0, ..at.clone() }.max(a), Pos { off: end, ..at }.min(b));
        from <= to && layout.selection_rects(&self.session.doc, &from, &to, page).iter().any(|(p, r)| *p == page && x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h)
    }

    /// A press beside words or on what is chosen. Whether it was one.
    pub(super) fn hand_press(&mut self, page: usize, x: f32, y: f32, e: &MouseDownEvent, cx: &mut Context<Self>) -> bool {
        if e.modifiers.shift {
            return false;
        }
        match self.under(page, x, y) {
            Some(Under::Edge(target)) => {
                if e.click_count == 2 {
                    self.hand.edge = None;
                    self.fit_column(&target, page, x, y, cx);
                } else if e.click_count == 1 {
                    self.hand.edge = Some(Held { target, page, from: (x, y), at: (x, y), keys: e.modifiers });
                }
                return true;
            }
            Some(Under::Row(table, row)) => self.hand.by = Some(By::Rows(self.story_here(), table, row)),
            Some(Under::Column(table, cell)) => self.hand.by = Some(By::Columns(self.story_here(), table, cell)),
            Some(Under::Lines) => {
                let layout = self.session.layout();
                let Some(at) = layout.pages.get(page).and_then(|p| layout.hit(page, p.body.x, y, StoryRef::Body)) else { return false };
                self.session.page_hint = page;
                let unit = match e.click_count { 1 => Unit::Line, 2 => Unit::Paragraph, _ => Unit::All };
                let (a, b) = self.span(&at, unit);
                self.choose(a.clone(), b.clone(), cx);
                self.hand.by = Some(By::Unit(unit, a, b));
                self.dragging = true;
                return true;
            }
            None => {
                if e.click_count == 1 && !e.modifiers.secondary(cx) && self.on_chosen(page, x, y) {
                    self.hand.carry = Some(Carry { down: e.clone(), to: None, page, copies: false });
                    return true;
                }
                return false;
            }
        }
        self.session.page_hint = page;
        self.dragging = true;
        self.grow_to(page, x, y, cx);
        true
    }

    /// The column left of a border as wide as the widest of its words asks, as far as the page's own margin. Those after it keep their widths.
    fn fit_column(&mut self, target: &ResizeTarget, page: usize, x: f32, y: f32, cx: &mut Context<Self>) {
        let table_resize::Edge::Column(line) = target.edge else { return };
        let Some(column) = line.checked_sub(1) else { return };
        let layout = self.session.layout();
        let Some(by) = fitted(&self.session.doc, target, column, layout.pages.get(page).map(|p| p.body.x + p.body.w)) else { return };
        if by.abs() > 0.5 {
            let zoom = self.zoom(&layout);
            self.run_to("table.resizeDrag", json!({"page": page, "x": x, "y": y, "toX": x + by, "toY": y, "shift": true, "reach": NEAR / zoom}), Some(View::Stays), cx);
        }
    }

    /// An inline picture pressed is chosen, and goes where it is carried.
    pub(super) fn carry_thing(&mut self, e: &MouseDownEvent, page: usize) {
        if self.wrap_here() == Some("inline") {
            self.hand.carry = Some(Carry { down: e.clone(), to: None, page, copies: false });
        }
    }

    fn choose(&mut self, anchor: Pos, focus: Pos, cx: &mut Context<Self>) {
        self.session.math = None;
        self.session.goal_x = None;
        self.session.pending = None;
        self.session.sel = Selection { anchor, focus };
        self.after_with(View::Stays, cx);
    }

    /// The word, sentence, line or paragraph a place is in. A paragraph has its end with it, and so has its last line.
    fn span(&mut self, at: &Pos, unit: Unit) -> (Pos, Pos) {
        let doc = &self.session.doc;
        let Some(p) = doc.para_at(at) else { return (at.clone(), at.clone()) };
        let on = |from: usize, to: usize| (Pos { off: from, ..at.clone() }, Pos { off: to, ..at.clone() });
        let past = || doc.next_para(at.story, &at.path).filter(|n| n.parent() == at.path.parent()).map_or(on(p.len(), p.len()).0, |path| Pos { story: at.story, path, off: 0 });
        match unit {
            Unit::Word => {
                let word = gpui_base::words::around(&p.text, at.off);
                on(word.start.min(at.off), word.end.max(at.off))
            }
            Unit::Sentence => {
                let (a, b) = p.sentence_at(at.off);
                on(a, b)
            }
            Unit::Paragraph => (on(0, 0).0, past()),
            Unit::All => (doc.start_of(at.story), doc.end_of(at.story)),
            Unit::Line => {
                let hint = self.session.page_hint;
                let Some((a, b)) = self.laid.borrow().as_ref().and_then(|l| l.line_bounds(at, hint)) else { return on(0, p.len()) };
                // The space a line is broken at is the line's.
                let rest = p.text.get(b.off..).unwrap_or("");
                let end = b.off + rest.len() - rest.trim_start_matches(' ').len();
                (a, if end >= p.len() { past() } else { on(end, end).0 })
            }
        }
    }

    /// A drag goes on by what is chosen now: the word a second press took,
    /// or the paragraph a third did.
    pub(super) fn grow_by(&mut self, unit: Unit) {
        let (a, b) = self.session.sel.ordered();
        self.hand.by = Some(By::Unit(unit, a, b));
        self.dragging = true;
    }

    /// The drag at a point of a page, where it goes on by more than letters.
    /// False where it does not.
    pub(super) fn grow_to(&mut self, page: usize, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        let layout = self.session.layout();
        let cells = match &self.hand.by {
            None => return false,
            Some(By::Unit(unit, from, to)) => {
                let (unit, from, to) = (*unit, from.clone(), to.clone());
                let Some(at) = layout.hit(page, x, y, from.story) else { return true };
                self.session.page_hint = page;
                let (a, b) = self.span(&at, unit);
                // Back past where it began, it holds from the end of that.
                if at < from { self.choose(to, a.min(from), cx) } else { self.choose(from, b.max(to), cx) }
                return true;
            }
            Some(By::Rows(story, table, first)) => {
                let now = nearest(y, cells_on(&layout, page, *story).filter(|c| c.0 == table).map(|(_, row, _, r)| (row, r.y, r.y + r.h))).unwrap_or(*first);
                Cells::new(*story, table.clone(), (now.min(*first), now.max(*first)), WHOLE)
            }
            Some(By::Columns(story, table, first)) => {
                let now = nearest(x, cells_on(&layout, page, *story).filter(|c| c.0 == table && c.1 == 0).map(|(_, _, cell, r)| (cell, r.x, r.x + r.w))).unwrap_or(*first);
                let Some(own) = self.session.doc.table(*story, table) else { return true };
                Cells::new(*story, table.clone(), (0, own.rows.len().saturating_sub(1)), (over(own, 0, now.min(*first)).0, over(own, 0, now.max(*first)).1))
            }
        };
        if let Some((a, b)) = cells.ends(&self.session.doc) {
            self.choose(a, b, cx);
        }
        true
    }

    /// The pointer moved with something held. Whether there was.
    pub(super) fn hand_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) -> bool {
        let held = e.pressed_button == Some(MouseButton::Left);
        if self.hand.edge.is_some() {
            let at = self.page_at(e.position);
            if let (true, Some((page, x, y)), Some(edge)) = (held, at, self.hand.edge.as_mut()) {
                if page == edge.page {
                    (edge.at, edge.keys) = ((x, y), e.modifiers);
                }
            } else if !held {
                self.hand.edge = None;
            }
            cx.notify();
            return true;
        }
        if self.hand.carry.is_none() {
            return false;
        }
        if !held {
            self.hand.carry = None;
            cx.notify();
            return true;
        }
        self.pointer = Some(e.position);
        self.carry_to(e.position, e.modifiers, cx);
        true
    }

    /// Whether what is chosen is on its way somewhere.
    pub(super) fn carrying(&self) -> bool {
        self.hand.carry.as_ref().is_some_and(|c| c.to.is_some())
    }

    pub(super) fn carry_to(&mut self, at: Point<Pixels>, keys: Modifiers, cx: &mut Context<Self>) {
        // A hand that shakes at a press carries nothing.
        if self.hand.carry.as_ref().is_none_or(|c| c.to.is_none() && crate::links::stayed(c.down.position, at)) {
            return;
        }
        let Some((page, x, y)) = self.page_at(at) else { return };
        let story = self.story_under(page, x, y);
        let Some(to) = self.session.layout().hit(page, x, y, story) else { return };
        if let Some(carry) = self.hand.carry.as_mut() {
            (carry.to, carry.page, carry.copies) = (Some(to), page, keys.alt);
        }
        self.blink.moved();
        cx.notify();
    }

    /// Where the caret shows what is carried would go.
    pub(super) fn carried_caret(&self, layout: &DocLayout) -> Option<(usize, f32, f32, f32)> {
        let carry = self.hand.carry.as_ref()?;
        let c = layout.caret_on(carry.to.as_ref()?, carry.page)?;
        Some((c.page, c.x, c.top, c.height))
    }

    /// The border held, as a line down or across its page.
    pub(super) fn edge_line(&self) -> Option<(usize, f32, bool)> {
        let held = self.hand.edge.as_ref().filter(|h| h.from != h.at)?;
        let across = matches!(held.target.edge, table_resize::Edge::Row(_));
        Some((held.page, if across { held.at.1 } else { held.at.0 }, !across))
    }

    /// Let go of. Whether something was held.
    pub(super) fn hand_lift(&mut self, cx: &mut Context<Self>) -> bool {
        (self.hand.by, self.hand.began) = (None, None);
        if let Some(Held { page, from, at, keys, .. }) = self.hand.edge.take() {
            if from != at {
                let zoom = { let l = self.session.layout(); self.zoom(&l) };
                let with = json!({"page": page, "x": from.0, "y": from.1, "toX": at.0, "toY": at.1, "shift": keys.shift, "reach": NEAR / zoom});
                self.run_to("table.resizeDrag", with, Some(View::Stays), cx);
            }
            cx.notify();
            return true;
        }
        let Some(carry) = self.hand.carry.take() else { return false };
        let Some(to) = carry.to else {
            // It went nowhere, so it was a press like any other; a picture stays chosen.
            if !self.here().is_some_and(tools::Here::drawn) {
                if let Some((page, x, y)) = self.page_at(carry.down.position) {
                    self.place(page, x, y, false, cx);
                }
            }
            return true;
        };
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| carried(&mut self.session, to, carry.copies))).unwrap_or(false);
        self.session.page_hint = carry.page;
        self.after_with(if done { View::Seen } else { View::Stays }, cx);
        true
    }

    /// Escape puts back what is held. Whether something was.
    pub(super) fn hand_drop(&mut self, cx: &mut Context<Self>) -> bool {
        let held = self.hand.carry.take().is_some() | self.hand.edge.take().is_some();
        if held {
            cx.notify();
        }
        held
    }
}

/// How much wider a column is to be for its words, or narrower. A table in another's cell has that cell for its room and grows no wider.
fn fitted(doc: &wordcraft_doc::Document, target: &ResizeTarget, column: usize, margin: Option<f32>) -> Option<f32> {
    let (least, most) = *wordcraft_layout::measure_table_columns(doc, doc.table(target.story, &target.table)?).get(column)?;
    let now = *target.widths().get(column)?;
    let more = if target.table.0.len() > 1 { 0. } else { (margin? - target.right()).max(0.) };
    Some(most.min((now + more).max(least)) - now)
}

/// A place counted from its story's end, which stays the same whatever is
/// done before it.
fn from_end(s: &Session, at: &Pos) -> (usize, usize) {
    let paths = s.doc.para_paths(at.story);
    let ix = paths.iter().position(|p| *p == at.path).unwrap_or(0);
    (paths.len() - ix, s.doc.para_at(at).map_or(0, |p| p.len().saturating_sub(at.off)))
}

fn to_start(s: &Session, story: StoryRef, (after, rest): (usize, usize)) -> Pos {
    let mut paths = s.doc.para_paths(story);
    let path = paths.swap_remove(paths.len().saturating_sub(after));
    let len = s.doc.para(story, &path).map_or(0, |p| p.len());
    Pos { story, path, off: len.saturating_sub(rest) }
}

/// What is chosen moved to a place outside it, or a second of it put there:
/// one step of undo, and it is what is chosen after. The space beside a word
/// goes with it, and where it lands there is one, as Word has it.
fn carried(s: &mut Session, to: Pos, copies: bool) -> bool {
    let was = s.sel.clone();
    let (mut a, mut b) = was.ordered();
    if to.story == a.story && to >= a && to <= b {
        return false;
    }
    let mut piece = s.doc.copy_range(&a, &b);
    let near = |s: &Session, at: &Pos| {
        let text = s.doc.para_at(at).map(|p| p.text.clone()).unwrap_or_default();
        (text.get(..at.off).and_then(|t| t.chars().next_back()), text.get(at.off..).and_then(|t| t.chars().next()))
    };
    let letter = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() && !gpui_base::words::unspaced(c));
    let words = piece.plain_text();
    let ((before, _), (_, after)) = (near(s, &a), near(s, &b));
    let whole = a.path == b.path && letter(words.chars().next()) && letter(words.chars().next_back()) && !letter(before) && !letter(after);
    let (mut lead, mut tail) = (0, 0);
    if whole {
        if !copies {
            if before == Some(' ') && !letter(after) {
                a.off -= 1;
            } else if before.is_none() && after == Some(' ') {
                b.off += 1;
            }
            if to.story == a.story && to >= a && to <= b {
                return false;
            }
        }
        let (left, right) = near(s, &to);
        if let Some(Block::Para(p)) = piece.blocks.first_mut() {
            if right.is_some_and(|c| c.is_alphanumeric()) {
                let (end, how) = (p.len(), p.props_at(p.len()).clone());
                tail = usize::from(p.insert_text(end, " ", &how).is_ok());
            }
            if left.is_some_and(|c| !c.is_whitespace() && !"([{\u{201C}\u{2018}".contains(c)) {
                let how = p.props_of_char(0).clone();
                lead = usize::from(p.insert_text(0, " ", &how).is_ok());
            }
        }
    }
    s.close_typing();
    s.checkpoint("Move");
    let kept = s.clipboard.replace(piece);
    let after_it = to.story == a.story && to > b;
    let (tail_a, tail_b) = (from_end(s, &a), from_end(s, &b));
    s.sel = Selection::caret(to.clone());
    s.join_next_undo();
    let put = s.run("edit.paste", &json!({})).is_ok();
    s.clipboard = kept;
    if !put {
        s.undo();
        s.sel = was;
        return false;
    }
    let end = s.sel.focus.clone();
    let mut now = Selection { anchor: Pos { off: to.off + lead, ..to.clone() }, focus: Pos { off: end.off - tail, ..end } };
    if !copies {
        let ends = (from_end(s, &now.anchor), from_end(s, &now.focus));
        s.sel = if after_it || to.story != a.story { Selection { anchor: a, focus: b } } else { Selection { anchor: to_start(s, a.story, tail_a), focus: to_start(s, b.story, tail_b) } };
        s.join_next_undo();
        let _ = s.run("text.delete", &json!({}));
        if after_it {
            now = Selection { anchor: to_start(s, to.story, ends.0), focus: to_start(s, to.story, ends.1) };
        }
    }
    s.sel = now;
    s.clamp_selection();
    true
}

#[cfg(test)]
mod tests {
    use super::{carried, Pos, Selection};
    use serde_json::json;
    use wordcraft_doc::Document;
    use wordcraft_engine::Session;

    fn session(text: &str) -> Session {
        let mut s = Session::new(Document::new());
        s.run("document.setText", &json!({ "text": text })).unwrap();
        s
    }

    fn text(s: &Session) -> Vec<String> {
        s.doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.text.clone()).collect()
    }

    fn choose(s: &mut Session, a: (usize, usize), b: (usize, usize)) {
        s.sel = Selection { anchor: Pos::body(a.0, a.1), focus: Pos::body(b.0, b.1) };
    }

    /// Words go on with one space each side, forward and back, and one undo
    /// brings them back.
    #[test]
    fn a_word_carried_takes_its_space_with_it() {
        let mut s = session("one two three four");
        choose(&mut s, (0, 4), (0, 7));
        assert!(carried(&mut s, Pos::body(0, 14), false));
        assert_eq!((text(&s), s.selected_text()), (vec!["one three two four".into()], "two".into()));
        assert!(carried(&mut s, Pos::body(0, 0), false));
        assert_eq!((text(&s), s.selected_text()), (vec!["two one three four".into()], "two".into()));
        s.undo();
        assert_eq!((text(&s), s.selected_text()), (vec!["one three two four".into()], "two".into()));
        s.undo();
        assert_eq!(text(&s), ["one two three four"]);
        // Onto itself it goes nowhere, and part of a word is moved as it is.
        choose(&mut s, (0, 4), (0, 7));
        assert!(!carried(&mut s, Pos::body(0, 5), false));
        choose(&mut s, (0, 4), (0, 6));
        assert!(carried(&mut s, Pos::body(0, 18), false));
        assert_eq!(text(&s), ["one o three fourtw"]);
    }

    #[test]
    fn a_paragraph_is_carried_whole_and_a_second_is_put_with_the_key() {
        let mut s = session("First.\nSecond.\nThird.\nLast.");
        choose(&mut s, (0, 0), (1, 0));
        assert!(carried(&mut s, Pos::body(3, 0), false));
        assert_eq!(text(&s), ["Second.", "Third.", "First.", "Last."]);
        choose(&mut s, (2, 0), (3, 0));
        assert!(carried(&mut s, Pos::body(0, 0), true));
        assert_eq!(text(&s), ["First.", "Second.", "Third.", "First.", "Last."]);
        s.undo();
        assert_eq!(text(&s), ["Second.", "Third.", "First.", "Last."]);
    }

    /// With changes tracked, what is moved is struck out where it was.
    #[test]
    fn carried_with_changes_tracked_both_places_say_so() {
        let mut s = session("one two three");
        s.run("review.trackChanges", &json!({"value": true})).unwrap();
        choose(&mut s, (0, 0), (0, 3));
        assert!(carried(&mut s, Pos::body(0, 13), false));
        assert_eq!(s.selected_text().trim(), "one");
        let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
        assert!(p.props_of_char(0).del.is_some());
        assert!(p.props_of_char(p.len() - 1).ins.is_some());
    }
}
