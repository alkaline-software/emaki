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

    /// How large a page of HTML or a picture shows, where that is what shows.
    pub(crate) fn page_shown(&self) -> Option<f32> {
        if !self.raw && self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Html(_))) {
            return Some(self.page_size);
        }
        self.picture_size()
    }

    /// Either of them so large.
    pub(crate) fn page_to(&mut self, to: f32, cx: &mut Context<Self>) {
        if !self.picture_to(to, cx) {
            self.page_zoom(to);
        }
        cx.notify();
    }

    /// How large words are set, of the size they have before a person changes
    /// it.
    pub(crate) fn words_shown(&self) -> f32 {
        let c = &self.cfg;
        if self.writes_here() { c.editor / c.whole.1.max(1.) } else { c.preview / c.whole.0.max(1.) }
    }

    /// Whether the file is words that are counted and checked: a text a person
    /// writes, as it reads or as it is written.
    pub(crate) fn has_words(&self) -> bool {
        self.view.as_ref().is_some_and(|v| v.source.is_some() && matches!(v.body, FileBody::Markdown(_) | FileBody::Code(..))) && crate::spelling::is_checked(&self.path)
    }

    /// Goes up with what is typed, and with each reading of the file.
    pub(crate) fn typed(&self) -> u64 {
        self.typed + ((self.serial as u64) << 32)
    }

    /// The caret's line and column in the text as it is written, from 1.
    pub(crate) fn caret_at(&self, cx: &App) -> Option<(usize, usize)> {
        let state = self.editor.as_ref().filter(|_| self.writes_here())?.state.read(cx);
        let at = state.cursor_position();
        Some((at.line as usize + 1, at.character as usize + 1))
    }
}
