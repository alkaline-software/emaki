//! The word a press takes, one rule for every pane that finds its own: a
//! Word document, a deck, a PDF. The toolkit's fields, the rendered editor
//! and the words a page shows ask the same `gpui_base::words`.

use std::ops::Range;

/// The word the letter at byte `at` is of, with no space after it; a mark
/// between words is taken by itself. Empty at the text's end.
pub(crate) fn of_letter(text: &str, at: usize) -> Range<usize> {
    let Some(letter) = text.get(at..).and_then(|t| t.chars().next()) else { return at..at };
    // No word reaches over a blank or a picture, so only what stands
    // between two is read, however long the paragraph.
    let blank = |c: char| c.is_whitespace() || c == '\u{fffc}';
    if blank(letter) {
        return at..at + letter.len_utf8();
    }
    let from = text[..at].char_indices().rev().find(|(_, c)| blank(*c)).map_or(0, |(i, c)| i + c.len_utf8());
    let to = text[at..].char_indices().find(|(_, c)| blank(*c)).map_or(text.len(), |(i, _)| at + i);
    let word = gpui_base::words::around(&text[from..to], at - from);
    if word.contains(&(at - from)) { from + word.start..from + word.end } else { at..at + letter.len_utf8() }
}

/// The same, counted in letters and not in bytes.
pub(crate) fn of_char(text: &str, at: usize) -> Range<usize> {
    let byte = |n: usize| text.char_indices().nth(n).map_or(text.len(), |(i, _)| i);
    let word = of_letter(text, byte(at));
    let count = |to: usize| text[..to].chars().count();
    count(word.start)..count(word.end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taken(text: &str, on: &str) -> String {
        text[of_letter(text, text.find(on).unwrap())].to_string()
    }

    #[test]
    fn a_word_is_taken_with_no_space_after_it() {
        let line = "This paper records the study, and it doesn\u{2019}t stop at 3.14.";
        assert_eq!(taken(line, "records"), "records");
        assert_eq!(taken(line, "s the"), "records");
        assert_eq!(taken(line, "study"), "study");
        assert_eq!(taken(line, "doesn"), "doesn\u{2019}t");
        assert_eq!(taken(line, "3.14"), "3.14");
        assert_eq!(taken(line, ","), ",");
        assert_eq!(taken(line, " paper"), " ");
        assert_eq!(of_letter(line, line.len()), line.len()..line.len());
        assert_eq!(of_letter("", 0), 0..0);
    }

    #[test]
    fn a_word_of_chinese_is_a_word_and_not_the_sentence() {
        assert_eq!(taken("比较严重的问题", "严"), "严重");
        assert_eq!(taken("在 New Jersey 的网络", "网"), "网络");
        assert_eq!(of_char("比较严重的问题", 3), 2..4);
        assert_eq!(of_char("one two", 6), 4..7);
    }
}
