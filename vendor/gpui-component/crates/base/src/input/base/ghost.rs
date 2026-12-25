//! What comes next, in gray after the caret and not in the text yet: laid out from the caret on, over rows of its own, with the words after the caret moved to its end and what is under them down by as many rows. (Studio addition.)

use gpui::{App, Bounds, ContentMask, Pixels, Point, ShapedLine, SharedString, TextAlign, TextRun, Window, point, px};

/// A suggestion laid out. All its places are from the top left of the line the caret is in.
pub struct Ghost {
    words: Vec<(Point<Pixels>, ShapedLine)>,
    /// The caret: where it stands along its row, and the row's top.
    caret: Point<Pixels>,
    left: Pixels,
    line_height: Pixels,
    /// How far the words after the caret on its row go.
    tail: Option<Point<Pixels>>,
    /// How many rows there are more than without it.
    rows: usize,
}

/// Where a suggestion is laid out.
pub struct GhostRoom {
    /// The caret, from the top left of its line: along its row, and the row's top.
    pub caret: Point<Pixels>,
    /// Where a row under the caret's begins.
    pub left: Pixels,
    /// Where a row the caret's line runs on to begins, in a field that keeps a line's indent as it wraps; a line of the suggestion's own then keeps its own.
    pub hang: Option<Pixels>,
    /// Where a row ends, for words that wrap.
    pub right: Option<Pixels>,
    /// How wide the words after the caret on its row are.
    pub tail: Pixels,
    pub line_height: Pixels,
}

impl Ghost {
    /// `run` is how the words are set, whatever its length; `split` cuts it by the words' scripts where the field does.
    pub fn new(words: &str, room: GhostRoom, font_size: Pixels, run: TextRun, split: &dyn Fn(&str, Vec<TextRun>) -> Vec<TextRun>, window: &Window) -> Ghost {
        let shape = |words: &str| {
            let runs = split(words, vec![TextRun { len: words.len(), ..run.clone() }]);
            window.text_system().shape_line(SharedString::from(words.to_string()), font_size, &runs, None)
        };
        let (mut x, mut row, mut out) = (room.caret.x, 0, Vec::new());
        for (i, line) in words.split('\n').enumerate() {
            if i > 0 {
                (x, row) = (room.left, row + 1);
            }
            let line = line.trim_end_matches('\r').replace('\t', "    ");
            let mut rest = line.as_str();
            let hang = room.hang.map_or(room.left, |own| {
                let own = if i == 0 { own } else { room.left + shape(&line[..line.len() - line.trim_start().len()]).width };
                // Room for words is kept beside a deep indent.
                room.right.map_or(own, |right| own.min(room.left + (right - room.left) * 0.5))
            });
            while !rest.is_empty() {
                let shaped = shape(rest);
                let (from, wide) = (point(x, room.line_height * row as f32), shaped.width);
                let Some(right) = room.right.filter(|right| x + wide > *right) else {
                    out.push((from, shaped));
                    x += wide;
                    break;
                };
                let fits = shaped.index_for_x((right - x).max(px(0.))).unwrap_or(0);
                let at = match break_before(rest, fits) {
                    // Nothing of it fits after the caret: it begins on the next row.
                    0 if x > hang => 0,
                    // A word wider than the room is cut.
                    0 => rest.char_indices().map(|(i, c)| i + c.len_utf8()).find(|&i| i >= fits).unwrap_or(rest.len()),
                    at => at,
                };
                if at > 0 {
                    out.push((from, shape(rest[..at].trim_end())));
                }
                rest = rest[at..].trim_start_matches(' ');
                (x, row) = (hang, row + 1);
            }
        }
        let tail = (room.tail > px(0.)).then(|| {
            if room.right.is_some_and(|right| x + room.tail > right) && x > room.left {
                (x, row) = (room.left, row + 1);
            }
            point(x - room.caret.x, room.line_height * row as f32)
        });
        Ghost { words: out, caret: room.caret, left: room.left, line_height: room.line_height, tail, rows: row }
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    /// The caret's line drawn round it, by `line`, which draws the whole of the line at the place it is given, and then the words themselves. `at` is where the line's top left is, `room` what of the window the line may draw in.
    pub fn paint(&self, at: Point<Pixels>, room: Bounds<Pixels>, window: &mut Window, cx: &mut App, line: &mut dyn FnMut(Point<Pixels>, &mut Window, &mut App)) {
        let (top, caret) = (at.y + self.caret.y, at.x + self.caret.x);
        let foot = top + self.line_height;
        let down = self.line_height * self.rows as f32;
        let mut part = |from: Point<Pixels>, to: Point<Pixels>, by: Point<Pixels>, window: &mut Window, cx: &mut App| {
            if to.x > from.x && to.y > from.y {
                window.with_content_mask(Some(ContentMask { bounds: Bounds::from_corners(from, to) }), |window| line(at + by, window, cx));
            }
        };
        if self.tail.is_none() && self.rows == 0 {
            part(room.origin, room.bottom_right(), Point::default(), window, cx);
        } else {
            // The rows over the caret's, the caret's up to it, the words after it at the suggestion's end, and the rows under it.
            part(room.origin, point(room.right(), top), Point::default(), window, cx);
            part(point(room.left(), top), point(caret, foot), Point::default(), window, cx);
            if let Some(by) = self.tail {
                part(point(caret, top) + by, point(room.right(), foot + by.y), by, window, cx);
            }
            // What stands down the whole line's side, a quote's bar, goes on beside the suggestion.
            part(point(room.left(), foot), point(at.x + self.left, foot + down), Point::default(), window, cx);
            part(point(room.left(), foot + down), room.bottom_right(), point(px(0.), down), window, cx);
        }
        for (place, words) in &self.words {
            _ = words.paint(point(at.x + place.x, top + place.y), self.line_height, TextAlign::Left, None, window, cx);
        }
    }
}

/// The last place at or before `fits` where a row may end: after a space, or by a letter of a script that is written without them.
fn break_before(words: &str, fits: usize) -> usize {
    let wide = |c: char| matches!(c as u32, 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF);
    // A close or a stop does not begin a row.
    let holds = |c: char| "，。、；：？！）》」』”’…".contains(c);
    let mut at = 0;
    let mut last = None;
    for (i, c) in words.char_indices().take_while(|(i, _)| *i <= fits) {
        if last.is_some_and(|l: char| (l == ' ' && c != ' ') || ((wide(l) || holds(l) || wide(c)) && !holds(c) && c != ' ')) {
            at = i;
        }
        last = Some(c);
    }
    at
}

/// The first word of a suggestion, with the room before it: what a press takes of it at a time. A line's end is a word, with the next line's indent.
pub fn next_word(words: &str) -> usize {
    let mut chars = words.char_indices().peekable();
    let mut kind = None;
    while let Some(&(i, c)) = chars.peek() {
        let now = match c {
            '\n' => 0,
            c if c.is_whitespace() => 1,
            c if c.is_alphanumeric() || c == '_' => 2,
            _ => 3,
        };
        let wide = |c: char| (0x2E80..=0x9FFF).contains(&(c as u32));
        match kind {
            // The room before a word is the word's.
            None | Some(1) => {}
            Some(0) if now == 1 => {
                chars.next();
                continue;
            }
            Some(was) if was != now || wide(c) => return i,
            _ => {}
        }
        kind = Some(now);
        chars.next();
    }
    words.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_ends_after_a_space_or_by_a_character() {
        assert_eq!(break_before("one two three", 9), 8);
        assert_eq!(break_before("one two three", 8), 8);
        assert_eq!(break_before("onetwothree", 9), 0);
        // Between any two characters, a stop kept with the one before it.
        assert_eq!(break_before("我们先写。然后", 9), 9);
        assert_eq!(break_before("我们先写。然后", 12), 9);
        assert_eq!(break_before("我们先写。然后", 15), 15);
    }

    #[test]
    fn a_suggestion_is_taken_a_word_at_a_time() {
        let words = |mut w: &str| {
            let mut out = Vec::new();
            while !w.is_empty() {
                let (a, b) = w.split_at(next_word(w));
                out.push(a.to_string());
                w = b;
            }
            out
        };
        assert_eq!(words("let total = a.b();"), ["let", " total", " =", " a", ".", "b", "();"]);
        assert_eq!(words("x;\n    y"), ["x", ";", "\n    ", "y"]);
        assert_eq!(words("我们 go"), ["我", "们", " go"]);
    }
}
