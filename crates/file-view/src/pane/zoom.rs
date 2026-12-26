//! The zoom of what has one of its own: ⌘+, ⌘− and ⌘0 go to the view that
//! draws the pages or the table.

use super::*;

impl Pane {
    /// Whether what shows is drawn larger and smaller by itself: pages,
    /// a table and a web page. Words go by the size in the settings.
    pub(crate) fn zooms(&self) -> bool {
        !self.raw && self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Picture(..) | FileBody::Grid(_) | FileBody::Word | FileBody::Deck | FileBody::Pdf | FileBody::Html(_)))
    }

    /// A step of the zoom, or with none as it was.
    pub(crate) fn zoom_step(&mut self, closer: Option<bool>, cx: &mut Context<Self>) {
        if self.picture_zoom(closer, cx) {
            return;
        }
        if let Some(grid) = self.grid().cloned() {
            let by = match closer {
                Some(true) => 1,
                Some(false) => -1,
                None => 0,
            };
            return grid.update(cx, |s, cx| s.zoom_step(by, cx));
        }
        if let Some(word) = self.word_here() {
            return word.update(cx, |w, cx| w.zoom_step(closer, cx));
        }
        if let Some(deck) = self.deck() {
            deck.update(cx, |d, cx| d.zoom(closer, cx));
            return;
        }
        if let Some(reader) = self.reader.clone() {
            reader.update(cx, |r, cx| r.zoom_step(closer, cx));
            return;
        }
        self.page_zoom_step(closer);
    }
}
