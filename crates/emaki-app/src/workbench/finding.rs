//! ⌘F in a conversation (`docs/conversation.md`, Find): when it looks, which match it goes to first, and the way there. What is looked through and lit is `found.rs`, and the scan `emaki_core::find`.

use std::collections::HashSet;
use std::time::Instant;

use emaki_core::find::{nearest, FindIndex};

use super::*;
use crate::found::{here_of, past_the_cut, view_id, Here, Shown};

/// A match in sight is left where it stands but for this much of the view at its foot, and one gone to stands this far down it: the family's rule (`file_view`'s `sight.rs`).
const UNDER: f32 = 0.25;
const LOW: f32 = 0.8;
/// The room at the view's head the bar stands over.
pub(super) const BAR_OVER: f32 = 56.;
/// How long a match not drawn yet (its text is being read, its round measured) is waited for.
const WAY_MOST: Duration = Duration::from_secs(4);

/// Where the reader was, for the first match to be the nearest to it.
#[derive(Default, Clone)]
pub(super) struct FindFrom {
    key: String,
    /// The list's place then, and the last one the find itself left it at: at any other, the reader has scrolled.
    top: Option<ListOffset>,
    left: Option<ListOffset>,
    /// How far into the round at the view's top it began, as a part of the round, and how many lines were in sight; the end of the conversation where it was there.
    along: f32,
    lines: f32,
    end: bool,
    /// The places of the words that were in sight then, each a match of the letters typed first: those that go on matching are still in sight there.
    seen: HashSet<(usize, Option<usize>, Option<usize>, usize)>,
}

/// The way to a match.
pub(super) struct FindWay {
    began: Instant,
    /// Since when its place is known.
    seen: Option<Instant>,
}

/// What is done once the matches are known.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Then {
    /// The nearest to where the reader was.
    Nearest,
    /// The conversation changed: the reader stays.
    Stay,
    /// The first in this round, or after it.
    Round(usize),
}

/// Which match a find begins at, and whether it goes up from there: of those in `sight` the first, going down; else the `nearest`, going up where that is above the reader (`from_line`). From the end of a conversation all there is is above, so it begins at the last and goes up.
fn begins(end: bool, sight: Option<(usize, usize)>, nearest: Option<usize>, places: &[f32], from_line: f32) -> (Option<usize>, bool) {
    match sight {
        Some((first, last)) => (Some(if end { last } else { first }), end),
        None => (nearest, end || nearest.and_then(|n| places.get(n)).is_some_and(|at| *at < from_line)),
    }
}

/// Which way a key steps (-1 up, 1 down): ↩ the way the find goes, ⇧↩ the other.
fn stepped(up: bool, back: bool) -> i64 {
    if up == back { 1 } else { -1 }
}

fn same(a: Option<ListOffset>, b: Option<ListOffset>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.item_ix == b.item_ix && (a.offset_in_item - b.offset_in_item).abs() < px(1.),
        (a, b) => a.is_none() && b.is_none(),
    }
}

impl Workbench {
    /// ⌘F: the find bar over the conversation showing, with the caret in it and the words of the last find selected. It looks for nothing until a letter or Return.
    pub(super) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Session {
            return;
        }
        // With the keyboard in the file shown beside it, the find is that
        // file's.
        if self.file_find(window, cx) {
            return;
        }
        if !self.find_open {
            self.find_open = true;
            self.find_live = false;
            self.head_room(true);
        }
        self.find_way = None;
        self.find_here();
        self.find_ready(cx);
        self.find_input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        cx.notify();
    }

    /// The room at the conversation's head for the bar to hang over comes or goes, and what a reader there sees stays where it is.
    fn head_room(&self, comes: bool) {
        let Some(d) = self.detail.as_ref().filter(|d| !d.list.is_following_tail()) else { return };
        let top = d.list.logical_scroll_top();
        if top.item_ix == 0 {
            let by = if comes { px(BAR_OVER) } else { -px(BAR_OVER) };
            d.list.scroll_to(ListOffset { item_ix: 0, offset_in_item: (top.offset_in_item + by).max(px(0.)) });
        }
    }

    /// The first match is measured from where the reader is now.
    fn find_here(&mut self) {
        let Some(d) = self.detail.as_ref() else { return };
        let view = d.list.viewport_bounds().size.height;
        let top = d.list.logical_scroll_top();
        let along = d.list.bounds_for_item(top.item_ix).map_or(0., |b| f32::from(top.offset_in_item) / f32::from(b.size.height).max(1.));
        self.find_from = FindFrom {
            key: d.key.clone(),
            top: Some(top),
            left: Some(top),
            along,
            lines: f32::from(view) / (self.chat_px() * 1.5),
            end: d.list.is_following_tail() || top.item_ix >= d.session.rounds.len(),
            seen: HashSet::new(),
        };
    }

    /// The words the bar scans, read off the window's thread as it opens.
    fn find_ready(&mut self, cx: &mut Context<Self>) {
        if self.detail.as_ref().is_some_and(|d| d.find.is_none()) {
            self.find_look(Then::Stay, cx);
        }
    }

    pub(super) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_open = false;
        self.head_room(false);
        self.find_quiet();
        self.focus_composer(window, cx);
        cx.notify();
    }

    /// Nothing is lit, and nothing is on its way.
    fn find_quiet(&mut self) {
        self.find_live = false;
        self.find_words.clear();
        self.find_hits.clear();
        self.find_places = Default::default();
        self.find_at = None;
        self.find_task = None;
        self.find_way = None;
        self.finds.look_for("");
        self.finds.stand_on(Here::Nowhere);
    }

    /// Open a session on a match from the search palette: the query goes
    /// into the find bar and the first hit in `round` (numbered from one,
    /// as the index numbers them) is the one the bar lands on once the
    /// session has loaded.
    pub(super) fn open_with_find(&mut self, key: &str, query: &str, round: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.find_quiet();
        self.find_input.update(cx, |s, cx| s.set_value(query.to_string(), window, cx));
        self.find_open = true;
        self.find_live = true;
        self.find_words = query.trim().to_string();
        self.find_pending = round.map(|r| r.saturating_sub(1));
        self.open_session(key, cx);
        self.side_show(key, true, cx);
        self.find_input.update(cx, |s, cx| s.focus(window, cx));
    }

    /// The session just loaded (or reloaded): keep the find bar's answer
    /// current without moving the reader, unless a palette hit asked to.
    pub(super) fn after_detail_loaded(&mut self, cx: &mut Context<Self>) {
        if !self.find_open {
            return;
        }
        if self.detail.as_ref().is_some_and(|d| d.key != self.find_from.key) {
            // Another conversation: the bar goes along, and stands on none of its matches yet.
            self.find_at = None;
            self.find_way = None;
            self.finds.stand_on(Here::Nowhere);
            self.find_here();
        }
        match self.find_pending.take() {
            Some(round) => self.find_look(Then::Round(round), cx),
            None => self.find_look(Then::Stay, cx),
        }
    }

    /// The query changed: looked for anew, and the reader taken to the nearest.
    pub(super) fn find_typed(&mut self, cx: &mut Context<Self>) {
        // A field says it changed at a Return too, which is a step on.
        let words = self.find_input.read(cx).value().trim().to_string();
        if self.find_live && words == self.find_words {
            return;
        }
        self.find_words = words;
        if self.find_words.is_empty() {
            self.find_quiet();
            return cx.notify();
        }
        self.find_live = true;
        // They have scrolled since: it is measured from there.
        let now = self.detail.as_ref().map(|d| d.list.logical_scroll_top());
        if self.detail.as_ref().is_some_and(|d| d.key != self.find_from.key) || !(same(now, self.find_from.left) || self.find_way.is_some()) {
            self.find_here();
        }
        self.find_look(Then::Nearest, cx);
    }

    /// The conversation's words brought up to its rounds and scanned, off the window's thread: a long session read as markdown is a second's work at first, and an hour's output is long to scan.
    fn find_look(&mut self, then: Then, cx: &mut Context<Self>) {
        let Some(d) = self.detail.as_ref() else { return };
        let (key, rounds, was) = (d.key.clone(), d.session.rounds.clone(), d.find.clone());
        let query = if self.find_live { self.find_input.read(cx).value().trim().to_string() } else { String::new() };
        let shown = Shown { explains: self.hub.explainer.cfg().enabled && emaki_core::explain::explains(d.session.agent) };
        // A look on its way to a match is not taken back by news of the conversation.
        let then = match (then, self.find_task.is_some(), self.find_then) {
            (Then::Stay, true, Some(before)) => before,
            _ => then,
        };
        self.find_then = Some(then);
        let looked = query.clone();
        let task = cx.background_spawn(async move {
            let index = match was {
                Some(was) if was.is_of(&rounds) => was,
                was => Arc::new(FindIndex::of(&rounds, was.as_deref(), &shown)),
            };
            let hits = index.find_by(&looked, &shown);
            let places = index.places(&hits);
            (index, hits, places)
        });
        self.find_task = Some(cx.spawn(async move |this, cx| {
            let (index, hits, places) = task.await;
            let _ = this.update(cx, |this, cx| {
                this.find_task = None;
                this.find_then = None;
                if !this.find_open {
                    return;
                }
                let Some(d) = this.detail.as_mut().filter(|d| d.key == key) else { return };
                d.find = Some(index);
                let was = this.find_at.and_then(|at| this.find_hits.get(at)).copied();
                (this.find_hits, this.find_places) = (hits, places);
                this.finds.look_for(&query);
                match then {
                    Then::Stay => {
                        this.find_at = was.and_then(|w| this.find_hits.iter().position(|h| *h == w));
                        this.find_stand();
                    }
                    Then::Round(round) => {
                        this.find_up = false;
                        this.find_at = this.find_hits.iter().position(|h| h.round >= round).or(this.find_hits.len().checked_sub(1));
                        this.find_go(cx);
                    }
                    Then::Nearest => {
                        this.find_at = None;
                        this.find_stand();
                        let there = this.detail.as_ref().is_some_and(|d| same(Some(d.list.logical_scroll_top()), this.find_from.top));
                        if there && this.find_from.seen.is_empty() {
                            // What is in sight is known once the matches are painted (`found_painted`).
                            this.find_choose = true;
                        } else {
                            this.find_first(Vec::new(), cx);
                        }
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Which match the conversation's texts light strongly.
    fn find_stand(&mut self) {
        let here = self.find_at.and_then(|at| self.find_hits.get(at)).map(|h| here_of(h, self.detail.as_ref().and_then(|d| d.find.as_ref()).and_then(|f| f.part(h))));
        self.finds.stand_on(here.unwrap_or_default());
    }

    /// Goes to the first match: one of those in sight from where the reader was, else the nearest to there.
    fn find_first(&mut self, sight: Vec<usize>, cx: &mut Context<Self>) {
        for ix in &sight {
            let h = self.find_hits[*ix];
            self.find_from.seen.insert((h.round, h.item, h.part, h.at));
        }
        let from = &self.find_from;
        let mut seen = self.find_hits.iter().enumerate().filter(|(_, h)| from.seen.contains(&(h.round, h.item, h.part, h.at))).map(|(ix, _)| ix);
        let sight = match (sight.iter().min(), sight.iter().max()) {
            (Some(first), Some(last)) => Some((*first, *last)),
            _ => seen.next().map(|first| (first, seen.last().unwrap_or(first))),
        };
        let (places, rounds) = (&self.find_places.1, &self.find_places.0);
        let last = rounds.last().copied().unwrap_or(0.);
        let top = from.top.map_or(0, |t| t.item_ix);
        let from_line = match (from.end, rounds.get(top), rounds.get(top + 1)) {
            (false, Some(a), Some(b)) => a + (b - a) * from.along,
            _ => last - from.lines,
        };
        let near = nearest(places, from_line, if from.end { last } else { from_line + from.lines });
        (self.find_at, self.find_up) = begins(from.end, sight, near, places, from_line);
        self.find_go(cx);
    }

    /// ↩ and ⌘G go on the way the find goes, ⇧↩ and ⌘⇧G the other way.
    pub(super) fn find_on(&mut self, back: bool, cx: &mut Context<Self>) {
        self.find_step(stepped(self.find_up, back), cx);
    }

    /// The bar's arrows go where they point, and the find goes that way from then on.
    pub(super) fn find_turn(&mut self, up: bool, cx: &mut Context<Self>) {
        // Where nothing is stood on yet the press finds the first, which says the way.
        if self.find_at.is_some() {
            self.find_up = up;
        }
        self.find_step(if up { -1 } else { 1 }, cx);
    }

    /// One up or down, wrapping at either end. The first press, on words left from the last find or in a conversation the bar has come along to, looks for the nearest.
    fn find_step(&mut self, delta: i64, cx: &mut Context<Self>) {
        // Other words are on their way to an answer, whose first match is gone to; news of the conversation holds no step up.
        if !self.find_open || self.find_task.is_some() && self.find_live && self.find_then != Some(Then::Stay) {
            return;
        }
        let n = self.find_hits.len() as i64;
        match self.find_at {
            Some(at) if n > 0 => {
                self.find_at = Some((at as i64 + delta).rem_euclid(n) as usize);
                self.find_go(cx);
            }
            // Words left from the last find are looked for now; those with an
            // answer already, and no match of it stood on, from here.
            _ if !self.find_live => self.find_typed(cx),
            _ if n > 0 => {
                self.find_here();
                self.find_first(Vec::new(), cx);
            }
            _ => {}
        }
    }

    /// The match the bar is on is stood on, whatever hides it opened, and the way there begun.
    fn find_go(&mut self, cx: &mut Context<Self>) {
        self.find_stand();
        let Some(h) = self.find_at.and_then(|at| self.find_hits.get(at)).copied() else { return cx.notify() };
        let fold = self.cfg.app.fold_runs;
        if let Some(d) = self.detail.as_mut() {
            let index = d.find.clone();
            let part = index.as_ref().and_then(|f| f.part(&h));
            let name = part.map_or("", |p| p.name.as_str());
            if let (Some(jx), Some(rnd)) = (h.item, d.session.rounds.get(h.round)) {
                let at = (h.round, jx);
                match rnd.items.get(jx) {
                    Some(Item::Tool(call)) if name == "ex" => {
                        d.open_explanations.insert(call.id.clone());
                    }
                    // Its head's line is there with the card shut.
                    Some(Item::Tool(call)) if name != "h" && !crate::found::is_shell(call) => {
                        d.open_tools.insert(at);
                        if name.contains('|') || part.is_none() && !call.subagent.is_empty() {
                            d.open_subagents.insert(at);
                        }
                    }
                    Some(Item::Thinking { .. }) => {
                        d.open_thoughts.insert(at);
                    }
                    _ => {}
                }
                if let Some(start) = crate::transcript::run_start(rnd, jx, fold) {
                    d.open_runs.insert((h.round, start));
                }
                if matches!(name, "cmd" | "out" | "err" | "diff" | "res" | "w" | "args") && part.is_some_and(|p| past_the_cut(&p.words, h.at)) {
                    d.whole_bodies.insert(at);
                }
                if name.starts_with("shell-") && part.is_some_and(|p| past_the_cut(&p.words, h.at)) {
                    d.whole_bodies.insert((h.round, 0));
                }
            }
            // A round out of sight is brought in for its words to be drawn;
            // one in sight stays until they say where they stand.
            let view = d.list.viewport_bounds();
            let shown = d.list.bounds_for_item(h.round).is_some_and(|b| b.bottom() > view.top() && b.top() < view.bottom());
            let last = h.round + 1 == d.session.rounds.len();
            if !shown && !(last && d.list.is_following_tail()) {
                d.list.scroll_to(ListOffset { item_ix: h.round, offset_in_item: px(0.) });
            }
        }
        self.reveal = None;
        self.find_way = Some(FindWay { began: Instant::now(), seen: None });
        cx.notify();
    }

    /// After every drawing of the conversation while words are lit in it: where they stand is known now.
    pub(crate) fn found_painted(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.find_choose) {
            let Some(d) = self.detail.as_ref() else { return };
            let view = d.list.viewport_bounds();
            let (index, over) = (d.find.clone(), view.top() + px(BAR_OVER));
            let mut spots: Vec<(String, usize)> = self.finds.in_sight().into_iter().filter(|(_, _, at)| at.top() >= over && at.bottom() <= view.bottom()).map(|(id, nth, _)| (id, nth)).collect();
            spots.sort();
            let rounds = d.list.logical_scroll_top().item_ix;
            // Only what is in sight can be among them.
            let shown = |round: usize| round + 1 >= rounds.min(d.session.rounds.len()) && d.list.bounds_for_item(round).is_none_or(|b| b.top() < view.bottom());
            let mut sight: Vec<usize> = Vec::new();
            if !spots.is_empty() {
                let mut of: Option<((usize, Option<usize>, Option<usize>), String)> = None;
                for (ix, h) in self.find_hits.iter().enumerate().filter(|(_, h)| shown(h.round)) {
                    let part = (h.round, h.item, h.part);
                    if of.as_ref().is_none_or(|(was, _)| *was != part) {
                        let Some(name) = index.as_ref().and_then(|f| f.part(h)).map(|p| p.name.clone()) else { continue };
                        of = Some((part, view_id(&name, h.round, h.item)));
                    }
                    if of.as_ref().is_some_and(|(_, id)| spots.binary_search_by(|(at, nth)| (at.as_str(), *nth).cmp(&(id.as_str(), h.nth))).is_ok()) {
                        sight.push(ix);
                    }
                }
            }
            return self.find_first(sight, cx);
        }
        self.find_arrive(cx);
    }

    /// The match gone to is brought to the upper part of the view, where it is not well in sight already, for as long as what it is in opens and is measured. In a card that scrolls it is brought into sight there first.
    fn find_arrive(&mut self, cx: &mut Context<Self>) {
        let Some(way) = self.find_way.as_mut() else { return };
        // The reader has the wheel.
        if way.began.elapsed() > WAY_MOST || self.content_wheel_at.is_some_and(|at| at > way.began) {
            self.find_way = None;
            return;
        }
        let Some(b) = self.finds.here_at() else { return };
        if way.seen.get_or_insert_with(Instant::now).elapsed() > FOLD_ANIM + Duration::from_millis(160) {
            self.find_way = None;
            return;
        }
        let Some(h) = self.find_at.and_then(|at| self.find_hits.get(at)).copied() else { return };
        let Some(d) = self.detail.as_ref() else { return };
        let name = d.find.as_ref().and_then(|f| f.part(&h)).map(|p| p.name.clone()).unwrap_or_default();
        let body = h.item.filter(|_| !matches!(name.as_str(), "" | "h" | "ex" | "t" | "tk" | "n" | "plan") && !name.starts_with("q|"));
        let body = body.map(|jx| if name.starts_with("shell-") { 0 } else { jx }).and_then(|jx| d.body_scrolls.get(&(h.round, jx))).map(|s| s.handle.clone());
        let mut b = b;
        let mut moved = false;
        if let Some(handle) = body.filter(|h| h.max_offset().y > px(0.)) {
            let (room, at) = (handle.bounds(), handle.offset());
            if b.top() < room.top() + px(4.) || b.bottom() > room.top() + room.size.height * LOW {
                let y = (at.y - (b.top() - room.top() - room.size.height * UNDER)).clamp(-handle.max_offset().y, px(0.));
                if (y - at.y).abs() > px(0.5) {
                    handle.set_offset(point(at.x, y));
                    b.origin.y += y - at.y;
                    moved = true;
                }
            }
        }
        let view = d.list.viewport_bounds();
        let room = view.size.height;
        let seen = b.top() >= view.top() + px(BAR_OVER).min(room / 6.) && b.bottom() <= view.top() + (room * LOW).max(room - px(160.));
        if !seen && room > px(0.) {
            let by = b.top() - view.top() - room * UNDER;
            let was = d.list.logical_scroll_top();
            d.list.scroll_by(by);
            moved |= !same(Some(was), Some(d.list.logical_scroll_top()));
        }
        self.find_from.left = Some(d.list.logical_scroll_top());
        if moved {
            cx.notify();
        }
    }

    /// Whether the match the find bar is on is this prompt's or item's.
    pub(crate) fn find_here_is(&self, round: usize, item: Option<usize>) -> bool {
        self.find_open && self.find_at.and_then(|at| self.find_hits.get(at)).is_some_and(|h| h.round == round && h.item == item)
    }
}

#[cfg(test)]
mod tests {
    // Not all of it: `gpui::test` would stand in for the attribute.
    use super::{begins, stepped};

    /// Matches at lines 10, 40, 80 and 95, the view from line 60 to 90 or at the end, from 70 on.
    #[test]
    fn a_find_goes_on_the_way_it_began() {
        let places = [10., 40., 80., 95.];
        // One in sight is the first, and the next is below it.
        assert_eq!(begins(false, Some((2, 2)), Some(2), &places, 60.), (Some(2), false));
        // The nearest above, and the nearest below.
        assert_eq!(begins(false, None, Some(1), &places, 45.), (Some(1), true));
        assert_eq!(begins(false, None, Some(3), &places, 85.), (Some(3), false));
        // At the end the last of those in sight, and up from there: none is passed over.
        assert_eq!(begins(true, Some((2, 3)), Some(3), &places, 70.), (Some(3), true));
        assert_eq!(begins(true, None, None, &places, 70.), (None, true));
        assert_eq!([stepped(true, false), stepped(true, true), stepped(false, false), stepped(false, true)], [-1, 1, 1, -1]);
    }
}
