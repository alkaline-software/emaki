//! The zoom of the file showing. ⌘+, ⌘− and ⌘0 go to the view that draws the
//! pages or the table where there is one. Words, as they read and as they are
//! written, are made larger here: against the size of the settings, which is
//! 100%, for as long as the file is open. A pinch and ⌘ with the wheel turn the
//! same, through `magnet.rs`, and what is under the fingers stays there.

use super::*;

/// The least and the most words are made of the size the settings have, and the
/// one size a gesture holds at.
const ENDS: (f32, f32) = (0.5, 4.);
const NOTCHES: [f32; 1] = [1.];

/// How many frames the code editor is put right in: it lays its lines out anew
/// in the first, and says where they are after it.
const FRAMES: u8 = 3;

/// A row of the code editor held under the fingers: a place in it, how far down
/// the row, and where in the window.
pub(super) struct Under {
    at: usize,
    by: f32,
    to: Point<Pixels>,
    frames: u8,
    since: std::time::Instant,
}

/// The size words are set in, so much larger, to an eighth of a point: a pinch
/// goes through every size there is, and each one's letters are drawn once.
pub(super) fn sized(size: f32, larger: f32) -> f32 {
    if larger == 1. { size } else { (size * larger * 8.).round() / 8. }
}

impl Pane {
    /// Whether what shows is words with no zoom of a view's own. A file in a
    /// frame is as large as the text it stands in.
    pub(crate) fn sizes_words(&self) -> bool {
        self.framed.is_none() && !self.zooms() && self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Markdown(_) | FileBody::Code(..) | FileBody::Notebook(_) | FileBody::Html(_) | FileBody::Grid(_) | FileBody::Picture(..)))
    }

    /// How large the words are, of the size the settings have: for what a
    /// product draws over them (`Host::over_words`).
    pub fn larger(&self) -> f32 {
        self.larger
    }

    /// The words so large. `about` a place where a gesture turns it, which stays
    /// under the fingers; without one the line the eye is on stays.
    pub(crate) fn words_to(&mut self, to: f32, about: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let to = to.clamp(ENDS.0, ENDS.1);
        if to == self.larger {
            return;
        }
        let by = to / self.larger;
        if self.framed.is_none() {
            self.hold_words(by, about, cx);
        }
        self.larger = to;
        let settings = cx.default_global::<Panes>().settings.clone();
        self.cfg = self.sized(&settings);
        cx.notify();
    }

    fn words_step(&mut self, closer: Option<bool>, cx: &mut Context<Self>) {
        let to = closer.map_or(1., |closer| crate::size::step(self.larger, closer, ENDS));
        self.words_to(to, None, cx);
    }

    fn words_turned(&mut self, by: f32, about: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.sizes_words() {
            return;
        }
        let to = match self.magnet.turn(self.larger, by, &NOTCHES, ENDS) {
            crate::magnet::To::Notch(ix) => NOTCHES[ix],
            crate::magnet::To::Size(z) => z,
        };
        self.words_to(to, Some(about), cx);
    }

    pub(super) fn words_pinched(&mut self, e: &PinchEvent, cx: &mut Context<Self>) {
        self.words_turned(crate::magnet::by_pinch(e.delta), e.position, cx);
    }

    /// ⌘ and the wheel over the words, for the window's router.
    pub(super) fn words_wheel(&self, cx: &Context<Self>) -> crate::scroll::Wheel {
        let me = cx.weak_entity();
        Rc::new(move |e: &ScrollEvent, _: &mut Window, cx: &mut App| {
            let _ = me.update(cx, |p, cx| p.words_turned(crate::magnet::by_wheel(e), e.position, cx));
        })
    }

    /// Before the words are `by` times as large: what is to stay where it is.
    fn hold_words(&mut self, by: f32, about: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let view = self.scroll.bounds();
        let written = self.raw || matches!(self.view.as_ref().map(|v| &v.body), Some(FileBody::Code(..)));
        if let Some(editor) = self.rendered() {
            // With no place of its own the editor holds the line the eye is on.
            if let Some(at) = about.filter(|at| view.contains(at)) {
                editor.update(cx, |e, _| e.hold_at(at));
            }
        } else if !written {
            // What is only read is all made larger alike.
            let at = about.map_or(px(0.), |at| at.y - view.top());
            let now = self.scroll.offset();
            self.scroll.set_offset(point(now.x, (at - (at - now.y) * by).min(px(0.))));
        }
        if written || self.has_beside() {
            self.hold_written(by, about, cx);
        }
    }

    /// The same for the text as it is written, alone or beside the words.
    fn hold_written(&mut self, by: f32, about: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) else { return };
        let s = state.read(cx);
        let (room, Some(line)) = (s.input_bounds(), s.line_height().filter(|h| *h > px(0.))) else { return };
        let about = about.filter(|at| room.contains(at));
        let fresh = |u: &Under| u.since.elapsed() < std::time::Duration::from_millis(260) && about.is_some_and(|at| (at.y - u.to.y).abs() < px(3.));
        // The gesture goes on with the row it began on, or each event would lose
        // a little of the way.
        if !self.held_under.as_ref().is_some_and(fresh) {
            let to = about.or_else(|| {
                let (_, y) = self.raw_line(cx)?;
                Some(point(room.left() + px(80.), y + px(1.)))
            });
            let to = to.unwrap_or_else(|| room.origin + point(px(80.), px(1.)));
            let at = s.offset_at(to);
            let top = s.range_to_bounds(&(at..at)).map_or(to.y, |b| b.top());
            self.held_under = Some(Under { at, by: (to.y - top) / line, to, frames: 0, since: std::time::Instant::now() });
        }
        if let Some(under) = &mut self.held_under {
            (under.frames, under.since) = (FRAMES, std::time::Instant::now());
            // Where it will be if every row breaks where it did, for the very next
            // frame; the ones after put right what broke elsewhere (`words_held`).
            let (at, now) = (under.to.y - room.top(), s.scroll_offset());
            let to = point(now.x, (at - (at - now.y) * by).min(px(0.)));
            state.update(cx, |s, cx| s.set_scroll_offset(to, cx));
        }
    }

    /// The row held put where it was, once the code editor has laid its lines
    /// out. Called at every draw.
    pub(super) fn words_held(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(under) = self.held_under.as_mut().filter(|u| u.frames > 0) else { return };
        under.frames -= 1;
        let (at, by, to) = (under.at, under.by, under.to.y);
        if under.frames < FRAMES - 1 {
            if let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) {
                state.update(cx, |s, cx| {
                    let (Some(b), Some(line)) = (s.range_to_bounds(&(at..at)), s.line_height()) else { return };
                    let off = to - (b.top() + line * by);
                    let (now, room) = (s.scroll_offset(), s.scroll_room().1);
                    let y = (now.y + off).clamp(-room, px(0.));
                    if (y - now.y).abs() > px(0.5) {
                        s.set_scroll_offset(point(now.x, y), cx);
                    }
                });
            }
        }
        let this = cx.entity().downgrade();
        window.on_next_frame(move |_, cx| {
            let _ = this.update(cx, |_, cx| cx.notify());
        });
    }

    /// Whether what shows is drawn larger and smaller by itself: pages,
    /// a table and a web page.
    pub(crate) fn zooms(&self) -> bool {
        !self.raw && self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Picture(..) | FileBody::Grid(_) | FileBody::Word | FileBody::Deck | FileBody::Pdf | FileBody::Html(_)))
    }

    /// A step of the zoom, or with none as it was.
    pub(crate) fn zoom_step(&mut self, closer: Option<bool>, cx: &mut Context<Self>) {
        if self.sizes_words() {
            return self.words_step(closer, cx);
        }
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
    use super::{broken, sized, uncoded, untagged};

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

    #[test]
    fn a_zoom_is_over_the_size_of_the_settings() {
        assert_eq!((sized(16., 1.), sized(15.3, 1.), sized(16., 1.5), sized(13., 1.1)), (16., 15.3, 24., 14.25));
    }
}
