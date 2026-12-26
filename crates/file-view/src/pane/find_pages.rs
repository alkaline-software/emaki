//! A note's find in the pages of its frames: what is looked for in its words is
//! looked for in each PDF, document and deck that stands in it, and a step goes
//! through all of them in the order they are read, a frame's after the words
//! over it.

use super::*;

/// A match: of the text by its place among the text's, or of a frame's pages by
/// the frame's line and its place there.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Stop {
    Words(usize),
    Pages(usize, usize),
}

/// Every match in the order it is read: `words` are the lines of the text's own,
/// `pages` each frame's line and how many it has.
fn in_order(words: &[usize], pages: &[(usize, usize)]) -> Vec<Stop> {
    let mut all: Vec<(usize, Stop)> = words.iter().enumerate().map(|(ix, line)| (*line, Stop::Words(ix))).collect();
    all.extend(pages.iter().flat_map(|(line, n)| (0..*n).map(move |ix| (*line, Stop::Pages(*line, ix)))));
    all.sort_by_key(|(line, _)| *line);
    all.into_iter().map(|(_, stop)| stop).collect()
}

impl Pane {
    /// At each draw with the find out: the frames' pages looked through for
    /// what the text is, and let go once it is not.
    pub(super) fn find_pages_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let on = self.finder.open && self.canvas().is_some();
        if !on && !self.finder.in_pages {
            return;
        }
        let (words, case, whole) = self.finder.plain_words(cx);
        let words = if on { words } else { String::new() };
        self.finder.in_pages = on;
        if on && !words.trim().is_empty() {
            self.ready_pages(window, cx);
        }
        for (_, reader) in self.framed_pages(cx) {
            reader.update(cx, |r, cx| r.find_for_note(&words, case, whole, cx));
        }
        if !on || words.is_empty() {
            self.finder.on_page = None;
        }
    }

    fn stops(&self, cx: &App) -> (Vec<Stop>, Vec<(usize, Entity<crate::reader::Reader>)>) {
        let Some(editor) = self.canvas() else { return Default::default() };
        let readers = self.framed_pages(cx);
        let pages: Vec<(usize, usize)> = readers.iter().map(|(line, r)| (*line, r.read(cx).found_for_note())).collect();
        (in_order(&editor.read(cx).found_lines(), &pages), readers)
    }

    /// A step through the text's matches and its frames'. False where no frame
    /// has any, and the text goes by itself.
    pub(super) fn find_step_pages(&mut self, on: bool, cx: &mut Context<Self>) -> bool {
        let (stops, readers) = self.stops(cx);
        let Some(editor) = self.canvas().filter(|_| stops.iter().any(|s| matches!(s, Stop::Pages(..)))) else { return false };
        let (_, at, _) = editor.read(cx).find_state();
        let here = match self.finder.on_page {
            Some((line, ix)) => stops.iter().position(|s| *s == Stop::Pages(line, ix)),
            None if at > 0 => stops.iter().position(|s| *s == Stop::Words(at - 1)),
            None => None,
        };
        let n = stops.len();
        let to = match (here, on) {
            (Some(here), true) => (here + 1) % n,
            (Some(here), false) => (here + n - 1) % n,
            (None, true) => 0,
            (None, false) => n - 1,
        };
        for (_, reader) in &readers {
            reader.update(cx, |r, cx| r.find_nth(None, cx));
        }
        match stops[to] {
            Stop::Words(ix) => {
                self.finder.on_page = None;
                editor.update(cx, |e, cx| e.find_to(ix, cx));
            }
            Stop::Pages(line, ix) => {
                self.finder.on_page = Some((line, ix));
                editor.update(cx, |e, cx| e.go_to_line(line, cx));
                if let Some((_, reader)) = readers.iter().find(|(l, _)| *l == line) {
                    reader.update(cx, |r, cx| r.find_nth(Some(ix), cx));
                }
            }
        }
        true
    }

    /// How many there are with the frames', and which it is on.
    pub(super) fn found_with_pages(&self, cx: &App) -> Option<(usize, usize)> {
        let (stops, _) = self.stops(cx);
        if !stops.iter().any(|s| matches!(s, Stop::Pages(..))) {
            return None;
        }
        let (_, at, _) = self.canvas()?.read(cx).find_state();
        let on = match self.finder.on_page {
            Some((line, ix)) => stops.iter().position(|s| *s == Stop::Pages(line, ix)),
            None if at > 0 => stops.iter().position(|s| *s == Stop::Words(at - 1)),
            None => None,
        };
        Some((stops.len(), on.map_or(0, |n| n + 1)))
    }
}

#[cfg(test)]
mod tests {
    use super::{in_order, Stop};

    #[test]
    fn matches_come_in_the_order_they_are_read() {
        assert_eq!(in_order(&[1, 9], &[(4, 2)]), [Stop::Words(0), Stop::Pages(4, 0), Stop::Pages(4, 1), Stop::Words(1)]);
        assert_eq!(in_order(&[], &[(4, 0)]), []);
    }
}
