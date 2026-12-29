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
        if !self.sized_to_read() { c.editor / c.whole.1.max(1.) } else { c.preview / c.whole.0.max(1.) }
    }

    /// Whether the file is words that are counted and checked: a text a person
    /// writes, as it reads or as it is written.
    pub(crate) fn has_words(&self) -> bool {
        self.view.as_ref().is_some_and(|v| v.source.is_some() && matches!(v.body, FileBody::Markdown(_) | FileBody::Code(..))) && crate::spelling::is_checked(&self.path)
    }

    /// Whether it is a page of words that is read as it looks: a web page or a
    /// notebook.
    pub(crate) fn reads_words(&self) -> bool {
        !self.raw && self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Html(_) | FileBody::Notebook(_)))
    }

    /// Its words as they are counted, made where they are counted: a web page's
    /// without its tags, a notebook's without its code.
    pub(crate) fn to_count(&self, cx: &App) -> Option<Box<dyn FnOnce() -> String + Send>> {
        match self.view.as_ref().map(|v| &v.body) {
            Some(FileBody::Html(page)) if !self.raw => {
                let page = page.clone();
                Some(Box::new(move || untagged(&page)))
            }
            Some(FileBody::Notebook(cells)) if !self.raw => {
                let cells = cells.clone();
                Some(Box::new(move || uncoded(&cells)))
            }
            Some(FileBody::Markdown(_)) => self.text(cx).map(|text| Box::new(move || broken(text)) as Box<dyn FnOnce() -> String + Send>),
            _ => self.text(cx).map(|text| Box::new(move || text) as Box<dyn FnOnce() -> String + Send>),
        }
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

    /// How many carets stand in the text as it is written.
    pub(crate) fn carets_here(&self, cx: &App) -> usize {
        self.editor.as_ref().filter(|_| self.writes_here()).map_or(0, |e| e.state.read(cx).caret_count())
    }
}

/// A markdown text with a line's end for each `<br>`, which parts two words and is none.
fn broken(text: String) -> String {
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find('<') {
        let tag = rest[at..].find('>').map(|end| &rest[at..at + end + 1]).filter(|tag| tag[1..tag.len() - 1].trim_end_matches(['/', ' ']).eq_ignore_ascii_case("br"));
        let (kept, put) = tag.map_or((at + 1, ""), |_| (at, "\n"));
        out.push_str(&rest[..kept]);
        out.push_str(put);
        rest = &rest[at + tag.map_or(1, str::len)..];
    }
    if out.is_empty() { text } else { out + rest }
}

/// The words of a web page: what is between its tags, less what a browser does
/// not show.
fn untagged(page: &str) -> String {
    let mut out = String::with_capacity(page.len() / 2);
    let mut rest = page;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if let Some(note) = rest.strip_prefix("<!--") {
            rest = note.find("-->").map_or("", |end| &note[end + 3..]);
            continue;
        }
        let name: String = rest[1..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        let Some(end) = rest.find('>') else { return out };
        rest = &rest[end + 1..];
        if matches!(name.as_str(), "script" | "style" | "head" | "template" | "noscript" | "svg") {
            let close = format!("</{name}");
            // ASCII letters alone are made small, so the places stay.
            rest = rest.to_ascii_lowercase().find(&close).map_or("", |at| &rest[at..]);
        }
        // Within a word a tag parts nothing: <b>w</b>ord.
        if !matches!(name.as_str(), "" | "a" | "b" | "i" | "em" | "strong" | "span" | "sub" | "sup" | "u" | "code" | "small" | "mark") {
            out.push(' ');
        }
    }
    out.push_str(rest);
    out.replace("&nbsp;", " ")
}

/// The words of a notebook's cells: its code and what that gave stand in fences.
fn uncoded(cells: &str) -> String {
    let mut out = String::new();
    let mut fence: Option<&str> = None;
    for line in cells.lines() {
        let mark = line.trim_start();
        let ticks = &mark[..mark.len() - mark.trim_start_matches('`').len()];
        match fence {
            Some(open) if ticks.len() >= open.len() && mark == ticks => fence = None,
            Some(_) => {}
            None if ticks.len() >= 3 => fence = Some(ticks),
            None => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{broken, uncoded, untagged};

    #[test]
    fn a_break_parts_two_words() {
        let n = |t: &str| wordcraft_doc::count_words(&broken(t.into()));
        assert_eq!((n("one<br>two"), n("| a<BR />b<br/>c |"), n("one <br> two"), n("a < b and <u>c</u>")), (2, 3, 2, 4));
        assert_eq!(broken("a < b <i>c".into()), "a < b <i>c");
    }

    #[test]
    fn only_what_is_read_is_counted() {
        let n = |s: String| wordcraft_doc::count_words(&s);
        assert_eq!(n(untagged("<html><head><title>No</title></head><body><!-- not this --><h1>Two words</h1><p>and <b>t</b>hree more</p><script>let a = '<b>';</script></body></html>")), 5);
        assert_eq!(n(untagged("a < b")), 1);
        assert_eq!(n(uncoded("Two words\n\n```python\nprint(1)\n```\n\nand three more\n````\n```\nx y\n````\nend")), 6);
    }
}
