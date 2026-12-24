//! What a debug build says of a window that does more than it shows.
//! (Studio addition.)
//!
//! Both of these cost nothing anyone sees while a product is made, with ten
//! rows and a fast machine, and a core of the computer a year later, with
//! five thousand. Said on the standard error, once each, as they first happen.

use crate::{Bounds, ElementId, Pixels};
use std::{
    collections::HashSet,
    fmt::Write as _,
    mem,
    time::{Duration, Instant},
};

/// More children than this out of sight in one box is a list built whole.
const ROWS_UNSEEN: usize = 200;

/// A window nobody touches, drawn whole this many times in a second for this
/// many seconds running, is drawn for something that could be a `live`, or for
/// nothing. A motion is over long before.
const DRAWN_STILL: usize = 15;
const STILL_FOR: usize = 10;

pub(crate) struct Waste {
    second: Instant,
    drawn: usize,
    running: usize,
    said: bool,
    lists: HashSet<String>,
}

impl Default for Waste {
    fn default() -> Self {
        Self {
            second: Instant::now(),
            drawn: 0,
            running: 0,
            said: false,
            lists: HashSet::new(),
        }
    }
}

impl Waste {
    /// A key, the pointer or the wheel: what is drawn now is drawn for it.
    pub fn touched(&mut self) {
        (self.second, self.drawn, self.running) = (Instant::now(), 0, 0);
    }

    pub fn drawn(&mut self) {
        self.drawn += 1;
        let since = self.second.elapsed();
        if since < Duration::from_secs(1) {
            return;
        }
        // A second with a pause after it is not one of many running.
        let still = since < Duration::from_millis(1500) && self.drawn >= DRAWN_STILL;
        self.running = if still { self.running + 1 } else { 0 };
        (self.second, self.drawn) = (Instant::now(), 0);
        if self.running >= STILL_FOR && !mem::replace(&mut self.said, true) {
            eprintln!(
                "gpui: waste: a window nobody touches is drawn whole over and over, {STILL_FOR} seconds now: what moves in it by itself is to be a `live`"
            );
        }
    }

    /// The children of a box, and what of it is in sight. True the first time
    /// it is found to have built far more than it shows.
    pub fn children(
        &mut self,
        within: &[ElementId],
        children: impl ExactSizeIterator<Item = Bounds<Pixels>>,
        sight: Bounds<Pixels>,
    ) -> bool {
        let len = children.len();
        if len <= ROWS_UNSEEN {
            return false;
        }
        let unseen = children.filter(|b| !b.intersects(&sight)).count();
        if unseen <= ROWS_UNSEEN {
            return false;
        }
        let mut place = String::new();
        for id in within {
            let _ = write!(place, "/{id}");
        }
        if !self.lists.insert(place.clone()) {
            return false;
        }
        eprintln!(
            "gpui: waste: a list of {len} is built whole at every draw, {unseen} of them out of sight, in {place}: build the rows in sight alone"
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{point, px, size};

    #[test]
    fn a_list_built_whole_is_said_once() {
        let row = |i: usize| Bounds::new(point(px(0.), px(i as f32 * 20.)), size(px(100.), px(20.)));
        let sight = Bounds::new(point(px(0.), px(0.)), size(px(100.), px(600.)));
        let (list, other) = ([ElementId::from("list")], [ElementId::from("other")]);
        let mut waste = Waste::default();
        assert!(!waste.children(&list, (0..200).map(row), sight), "a list of a few screens");
        assert!(waste.children(&list, (0..1000).map(row), sight));
        assert!(!waste.children(&list, (0..1000).map(row), sight), "said already");
        assert!(waste.children(&other, (0..1000).map(row), sight));
        let all = Bounds::new(point(px(0.), px(0.)), size(px(100.), px(20000.)));
        assert!(!waste.children(&[], (0..1000).map(row), all), "all of it is in sight");
    }
}
