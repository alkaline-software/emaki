//! Where a text was left: the way it was shown, the first line in view and how
//! far down it stood, and the caret, each line by its number and its words, so
//! that a file changed since opens at the same ones (`crate::left`). One only
//! read has its scroll.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::*;
use crate::left::{known_by, nearest, Left, Leaves};

/// The draws a place is put right in: what stands over it (a picture, a
/// formula) has its height a draw or two after the first.
const FRAMES: u8 = 4;

#[derive(Serialize, Deserialize)]
pub(super) struct Place {
    /// As it is written, where that is not how files open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) raw: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    top: Option<Line>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    caret: Option<Line>,
    /// How far down a file that is only read was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    down: Option<f32>,
    /// The language it was said to be in at its foot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) language: Option<String>,
}

/// A line by its number and its words, and a place on it: how far down the
/// view it stands, or the caret's byte in it.
#[derive(Serialize, Deserialize)]
struct Line {
    line: usize,
    words: String,
    at: f32,
}

/// A place on its way.
#[derive(Default)]
pub(super) struct Going {
    frames: u8,
    top: Option<(usize, Pixels)>,
}

impl Place {
    pub(super) fn of(left: &Left) -> Option<Place> {
        serde_json::from_value(left.back()?.clone()).ok()
    }
}

impl Pane {
    /// A kind whose place this keeps: Word, sheets, decks and PDFs keep their own.
    fn place_mine(&self) -> bool {
        self.showing() && self.untitled.is_none() && self.view.as_ref().is_some_and(|v| match v.body {
            FileBody::Markdown(_) | FileBody::Notebook(_) | FileBody::Code(..) => true,
            FileBody::Html(_) | FileBody::Grid(_) => self.raw,
            _ => false,
        })
    }

    fn line_words(text: &ropey::Rope, line: usize) -> String {
        let lf = ropey::LineType::LF;
        if line >= text.len_lines(lf) {
            return String::new();
        }
        known_by(&text.line(line, lf).chars().take(400).collect::<String>())
    }

    /// The text whose lines a place is told by: the side's that shows.
    fn place_text(&self, cx: &App) -> Option<ropey::Rope> {
        match self.canvas().filter(|_| doc::notebook(&self.path)) {
            Some(e) => Some(e.read(cx).rope()),
            None => self.editor.as_ref().map(|ed| ed.state.read(cx).text().clone()),
        }
    }

    /// The first line with words from one on, as an empty one is found again
    /// nowhere; the line itself where none is near.
    fn told_line(text: &ropey::Rope, line: usize) -> usize {
        (line..line + 12).find(|l| !Self::line_words(text, *l).is_empty()).unwrap_or(line)
    }

    /// Whether the side showing has been laid out.
    fn place_ready(&self, cx: &App) -> bool {
        match self.canvas() {
            Some(e) => e.read(cx).painted() && self.scroll.bounds().size.height > px(0.),
            None if self.writes_here() => self.editor.as_ref().is_some_and(|ed| ed.state.read(cx).line_top(0).is_some()) && self.editor_at.get().size.height > px(0.),
            None => self.scroll.max_offset().y > px(0.),
        }
    }
}

impl Leaves for Pane {
    fn left(&mut self) -> &mut Left {
        &mut self.left
    }

    fn left_path(&self) -> &Path {
        &self.path
    }

    fn standing(&self, cx: &App) -> Option<Value> {
        // Neither while it is turned, nor before it is drawn.
        if !self.place_mine() || self.turn.is_some() || self.going.frames > 0 || !self.place_ready(cx) {
            return None;
        }
        let raw = (self.raw != self.cfg.raw && self.view.as_ref().is_some_and(shows_two_ways)).then_some(self.raw);
        let mut place = Place { raw, top: None, caret: None, down: None, language: self.tongue.map(str::to_string) };
        // A notebook's cells are a text of their own, kept by their lines alone.
        let text = self.place_text(cx);
        match (self.canvas(), text) {
            (Some(editor), Some(text)) => {
                let e = editor.read(cx);
                let view = self.scroll.bounds();
                let line = Self::told_line(&text, e.line_from(view.top())?);
                place.top = Some(Line { line, words: Self::line_words(&text, line), at: f32::from(e.line_top(line)? - view.top()) });
                let (line, col) = e.caret_place();
                place.caret = Some(Line { line, words: Self::line_words(&text, line), at: col as f32 });
            }
            (None, Some(text)) if self.writes_here() => {
                let s = self.editor.as_ref()?.state.read(cx);
                let first = Self::told_line(&text, s.visible_row_range()?.start);
                let at = s.line_top(first)?.0 + s.scroll_offset().y;
                place.top = Some(Line { line: first, words: Self::line_words(&text, first), at: f32::from(at) });
                let caret = s.cursor().min(text.len());
                let line = text.byte_to_line_idx(caret, ropey::LineType::LF);
                let from = text.line_to_byte_idx(line, ropey::LineType::LF);
                place.caret = Some(Line { line, words: Self::line_words(&text, line), at: (caret - from) as f32 });
            }
            _ => place.down = Some(-f32::from(self.scroll.offset().y)),
        }
        serde_json::to_value(place).ok()
    }

    fn go_back(&mut self, at: &Value, _: &mut Window, cx: &mut Context<Self>) -> bool {
        if matches!(self.view.as_ref().map(|v| &v.body), None | Some(FileBody::Reading)) {
            return false;
        }
        // Another kind's, or a part of the file a link or the product asked for.
        let Some(place) = serde_json::from_value::<Place>(at.clone()).ok().filter(|_| self.place_mine() && self.part_due.is_none() && self.place_due.is_none() && self.finder.asked.is_none()) else { return true };
        if !self.place_ready(cx) {
            return false;
        }
        if self.going.frames == 0 {
            self.going.frames = FRAMES;
            if let Some(text) = self.place_text(cx).filter(|_| self.canvas().is_some() || self.writes_here()) {
                let lf = ropey::LineType::LF;
                let count = text.len_lines(lf);
                let find = |l: &Line| nearest(count, l.line, &l.words, |n| Self::line_words(&text, n));
                self.going.top = place.top.as_ref().map(|l| (find(l), px(l.at)));
                if let Some(caret) = &place.caret {
                    let line = find(caret);
                    let (from, words) = (text.line_to_byte_idx(line, lf), text.line(line, lf).to_string());
                    let mut col = (caret.at.max(0.) as usize).min(words.trim_end_matches(['\n', '\r']).len());
                    while !words.is_char_boundary(col) {
                        col -= 1;
                    }
                    let byte = from + col;
                    if let Some(editor) = self.canvas() {
                        let plain = crate::sublime::plain_range(&text.to_string(), &(byte..byte));
                        editor.update(cx, |e, cx| e.carry_selection(plain, cx));
                    } else if let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) {
                        state.update(cx, |s, cx| s.set_selected_range(byte..byte, cx));
                    }
                }
            }
        }
        match self.going.top {
            Some((line, at)) if self.writes_here() => self.raw_to(line, self.raw_top(cx) + at, cx),
            Some((line, at)) => self.rendered_to(line, self.scroll.bounds().top() + at, cx),
            None => {
                let to = px(-place.down.unwrap_or(0.)).clamp(-self.scroll.max_offset().y, px(0.));
                self.scroll.set_offset(point(self.scroll.offset().x, to));
            }
        }
        self.going.frames -= 1;
        self.going.frames == 0
    }
}
