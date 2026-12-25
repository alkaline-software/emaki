//! A file that shows two ways turned from one to the other: the caret and the
//! place read go along, so the words under the eye are the same ones before
//! and after.

use super::*;

/// A turn on its way: the line the eye was on and how far down the window it
/// stood, the selection the other side had, and the frames the side turned to
/// still has to be laid out and put right in.
pub(crate) struct Turn {
    line: Option<(usize, Pixels)>,
    caret: Option<std::ops::Range<usize>>,
    frames: u8,
}

/// The first frame of a side made anew says how tall its lines are, and a
/// picture or a formula among them may say otherwise a frame later.
const FRAMES: u8 = 4;

impl Pane {
    /// Called with the side still showing that is turned from.
    pub(crate) fn turn_begin(&mut self, cx: &App) {
        // A notebook's cells are no lines of its JSON.
        let apart = self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Notebook(_)));
        let (line, caret) = match (self.raw, self.rendered()) {
            _ if apart => (None, None),
            (true, _) => (self.raw_line(cx), self.editor.as_ref().map(|ed| {
                let s = ed.state.read(cx);
                crate::sublime::plain_range(&s.text().to_string(), &s.selected_range())
            })),
            (false, Some(editor)) => (self.rendered_line(cx), Some(editor.read(cx).selection_bytes())),
            (false, None) => (self.grid_line(cx), self.grid_row(cx)),
        };
        if !self.raw {
            self.left_at = self.scroll.offset().y;
        }
        self.turn = Some(Turn { line, caret, frames: FRAMES });
    }

    /// At each frame until the side turned to stands where the other did.
    pub(crate) fn turn_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut turn) = self.turn.take() else {
            if let Some(editor) = self.rendered().filter(|_| !self.focus_due) {
                self.wrote_here = editor.read(cx).keyboard().is_focused(window);
            }
            return;
        };
        if turn.frames == FRAMES {
            if !self.raw {
                // Its own last place, which the words' place is found from.
                self.scroll.set_offset(point(self.scroll.offset().x, self.left_at));
            }
            if let Some(caret) = turn.caret.take() {
                self.turn_caret(caret, cx);
            }
        }
        if let Some((line, y)) = turn.line {
            if self.raw {
                self.raw_to(line, y, cx);
            } else if let Some(sheet) = self.grid().cloned() {
                if turn.frames == FRAMES {
                    sheet.update(cx, |s, cx| {
                        let at = s.text().map_or(0, |t| t.split_inclusive('\n').take(line).map(str::len).sum());
                        s.eye_to(at, y, cx)
                    });
                }
            } else {
                self.rendered_to(line, y, cx);
            }
        }
        turn.frames -= 1;
        if turn.frames > 0 {
            self.turn = Some(turn);
            let this = cx.entity().downgrade();
            window.on_next_frame(move |_, cx| {
                let _ = this.update(cx, |_, cx| cx.notify());
            });
        }
    }

    fn turn_caret(&mut self, caret: std::ops::Range<usize>, cx: &mut Context<Self>) {
        if self.raw {
            let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) else { return };
            state.update(cx, |s, cx| {
                let own = crate::sublime::own_range(&s.text().to_string(), &caret);
                if own != s.selected_range() {
                    let at = s.scroll_offset();
                    s.set_selected_range(own, cx);
                    s.set_scroll_offset(at, cx);
                }
            });
        } else if let Some(editor) = self.rendered() {
            editor.update(cx, |e, cx| e.carry_selection(caret, cx));
        } else if let Some(sheet) = self.grid().cloned() {
            sheet.update(cx, |s, cx| s.to_byte(caret.end, cx));
        }
    }

    /// Where in the text the grid's cell in hand begins its row.
    fn grid_row(&self, cx: &App) -> Option<std::ops::Range<usize>> {
        let at = self.grid()?.read(cx).row_byte()?;
        Some(at..at)
    }

    fn grid_line(&self, cx: &App) -> Option<(usize, Pixels)> {
        let sheet = self.grid()?.read(cx);
        let (at, y) = sheet.eye()?;
        Some((sheet.text()?.as_bytes()[..at].iter().filter(|b| **b == b'\n').count(), y))
    }

    /// Where the top of the raw editor's view is in the window.
    pub(super) fn raw_top(&self) -> Pixels {
        self.editor_at.get().top() + px(8.)
    }

    /// The caret's line where it is in view, else the first line whole in it.
    fn raw_line(&self, cx: &App) -> Option<(usize, Pixels)> {
        let s = self.editor.as_ref()?.state.read(cx);
        let (_, view) = s.line_top(0)?;
        let y = |line: usize| s.line_top(line).map_or(px(0.), |(top, _)| top + s.scroll_offset().y);
        in_view(s.cursor_position().line as usize, lines_in(s.text()), y, px(0.), view).map(|line| (line, self.raw_top() + y(line)))
    }

    fn rendered_line(&self, cx: &App) -> Option<(usize, Pixels)> {
        let editor = self.rendered()?;
        let e = editor.read(cx);
        e.line_top(0)?;
        let (text, view) = (e.text(), self.scroll.bounds());
        let caret = text[..e.caret_byte().min(text.len())].matches('\n').count();
        let y = |line: usize| e.line_top(line).unwrap_or_default();
        in_view(caret, text.matches('\n').count() + 1, y, view.top(), view.bottom()).map(|line| (line, y(line)))
    }

    pub(super) fn raw_to(&mut self, line: usize, y: Pixels, cx: &mut Context<Self>) {
        let top = self.raw_top();
        let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) else { return };
        state.update(cx, |s, cx| {
            let Some((at, _)) = s.line_top(line) else { return };
            let (now, room) = (s.scroll_offset(), s.scroll_room().1);
            let to = (y - top - at).clamp(-room.max(px(0.)), px(0.));
            s.set_scroll_offset(point(now.x, to), cx);
        });
    }

    pub(super) fn rendered_to(&mut self, line: usize, y: Pixels, cx: &mut Context<Self>) {
        let Some(at) = self.rendered().and_then(|e| e.read(cx).line_top(line)) else { return };
        let now = self.scroll.offset();
        let to = (now.y + y - at).clamp(-self.scroll.max_offset().y, px(0.));
        self.scroll.set_offset(point(now.x, to));
    }
}

fn lines_in(text: &ropey::Rope) -> usize {
    text.chunks().map(|c| c.bytes().filter(|b| *b == b'\n').count()).sum::<usize>() + 1
}

/// The line a turn is held by: the caret's where it stands in view, else the
/// first that begins in it. `y` goes down with the lines.
fn in_view(caret: usize, lines: usize, y: impl Fn(usize) -> Pixels, top: Pixels, bottom: Pixels) -> Option<usize> {
    if (top..bottom).contains(&y(caret)) {
        return Some(caret);
    }
    let (mut from, mut to) = (0, lines);
    while from < to {
        let mid = (from + to) / 2;
        if y(mid) < top { from = mid + 1 } else { to = mid }
    }
    Some(from.min(lines.checked_sub(1)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_turn_is_held_by_the_caret_or_the_top_line() {
        // Lines of ten points, scrolled two and a half of them down.
        let y = |line: usize| px(line as f32 * 10. - 25.);
        assert_eq!(in_view(4, 100, y, px(0.), px(50.)), Some(4));
        assert_eq!(in_view(0, 100, y, px(0.), px(50.)), Some(3));
        assert_eq!(in_view(90, 100, y, px(0.), px(50.)), Some(3));
        assert_eq!(in_view(9, 2, y, px(0.), px(50.)), Some(1));
        assert_eq!(in_view(0, 0, y, px(0.), px(50.)), None);
    }
}
