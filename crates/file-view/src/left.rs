//! Where a file was left, for it to open there again, after the app was
//! started anew too. A pane says where it stands and how it goes back
//! (`Leaves`) and calls `keep` as it is drawn; the places are kept by path with
//! the PDFs' (`reader/places.rs`).

use std::path::Path;

use gpui::{App, Context, Window};
use serde_json::Value;

use crate::reader::places;

/// How many draws a place waits for its file to be laid out.
const TRIES: u16 = 240;

/// A pane's own: the place still to go back to.
#[derive(Default)]
pub(crate) struct Left {
    back: Option<Value>,
    tries: u16,
}

impl Left {
    /// Of a file just opened.
    pub(crate) fn of(path: &Path) -> Left {
        Left { back: places::left(path), tries: 0 }
    }

    pub(crate) fn back(&self) -> Option<&Value> {
        self.back.as_ref()
    }
}

pub(crate) trait Leaves: Sized + 'static {
    fn left(&mut self) -> &mut Left;
    fn left_path(&self) -> &Path;
    /// Where it stands. None while that is not known.
    fn standing(&self, cx: &App) -> Option<Value>;
    /// Back to a place, or the nearest there is in a file that has changed
    /// since. False while the file is not laid out yet.
    fn go_back(&mut self, at: &Value, window: &mut Window, cx: &mut Context<Self>) -> bool;
}

/// At every draw of a pane: back to where the file was left, once it can be,
/// and from then on where it stands is kept.
pub(crate) fn keep<T: Leaves>(pane: &mut T, window: &mut Window, cx: &mut Context<T>) {
    if let Some(at) = pane.left().back.take() {
        if !pane.go_back(&at, window, cx) && pane.left().tries < TRIES {
            let left = pane.left();
            left.tries += 1;
            left.back = Some(at);
            window.request_animation_frame();
        }
        return;
    }
    if let Some(at) = pane.standing(cx) {
        places::leave(pane.left_path(), at, cx);
    }
}

/// The line a place was on, in a text that may have changed since: `line` where
/// it still has those words, else the nearest that has, else as far down.
pub(crate) fn nearest(count: usize, line: usize, words: &str, of: impl Fn(usize) -> String) -> usize {
    let last = count.saturating_sub(1);
    // In a file that is shorter now, from its end.
    let line = line.min(last);
    if words.is_empty() || of(line) == words {
        return line;
    }
    (1..count).flat_map(|n| [line.checked_sub(n), line.checked_add(n)]).flatten().filter(|l| *l <= last).find(|l| of(*l) == words).unwrap_or(line)
}

/// A line's words as they are kept: enough of them to know it by.
pub(crate) fn known_by(line: &str) -> String {
    line.trim().chars().take(80).collect()
}

#[cfg(test)]
mod tests {
    use super::nearest;

    #[test]
    fn a_line_is_found_again_in_a_file_that_changed() {
        let lines = ["a", "b", "c", "b", "d"];
        let at = |line, words: &str| nearest(lines.len(), line, words, |l| lines[l].to_string());
        assert_eq!(at(2, "c"), 2);
        // Moved, up or down, and the nearer of two.
        assert_eq!(at(0, "d"), 4);
        assert_eq!(at(4, "b"), 3);
        assert_eq!(at(90, "a"), 0);
        // Gone: as far down as there is.
        assert_eq!(at(1, "x"), 1);
        assert_eq!(at(90, "x"), 4);
        assert_eq!(at(90, ""), 4);
        assert_eq!(nearest(0, 5, "x", |_| String::new()), 0);
    }
}
