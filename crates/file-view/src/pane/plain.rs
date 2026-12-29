//! A text file of words (`.txt`, `.text`): a page to read and to write on, its
//! column as wide as a markdown page's, in the face and the size words are read
//! in, with no numbers beside its lines. It is the same editor code has, since
//! the text is its own marks and nothing in it is drawn as anything else. A log,
//! a configuration and code stay as they are: their lines are looked up by number
//! and fill the window.
//!
//! A text lined up by spaces (columns of figures, a drawing made of signs)
//! keeps a face whose letters are one width, or its columns come apart. That is
//! read as the file is opened, so the face never changes under someone writing.

use super::*;

/// How many lines are read to tell, and how many of them are lined up, one in
/// so many, for the text to be.
const READ: usize = 400;
const ONE_IN: usize = 6;

/// Whether a file is one of these, by its extension.
pub(crate) fn is_plain(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("txt") || e.eq_ignore_ascii_case("text"))
}

/// Whether a line has something put under or over what other lines have there:
/// three spaces or a tab between two words, or a frame drawn with signs.
fn lined(line: &str) -> bool {
    let line = line.trim();
    if line.chars().any(|c| ('\u{2500}'..='\u{259f}').contains(&c)) {
        return true;
    }
    let frame = |c: char| matches!(c, '+' | '|' | '-' | '=' | ' ');
    if line.len() > 2 && line.starts_with(['+', '|']) && line.ends_with(['+', '|']) && (line.chars().all(frame) || line.starts_with('|')) {
        return true;
    }
    // Two spaces after a sentence are a way of writing.
    line.contains('\t') || line.contains("   ")
}

/// Whether a text is lined up by spaces, by its first lines.
pub(crate) fn lined_up(text: &str) -> bool {
    let (mut all, mut some) = (0, 0);
    for line in text.lines().filter(|l| !l.trim().is_empty()).take(READ) {
        all += 1;
        some += usize::from(lined(line));
    }
    some > 1 && some * ONE_IN >= all
}

impl Pane {
    /// Whether what shows is a text of words set as a page.
    pub(crate) fn plain_page(&self) -> bool {
        self.view.as_ref().is_some_and(|v| matches!(v.body, FileBody::Code(..)) && is_plain(&v.path))
    }

    /// Whether what shows is set in the size of what is read: all but code and a
    /// text as it is written.
    pub(crate) fn sized_to_read(&self) -> bool {
        !self.writes_here() || self.plain_page()
    }

    /// The toolkit's editor set as a page: its face, its size, its lines, and
    /// its words in the column `left` from the sheet's edge and `right` from the
    /// other.
    pub(super) fn plain_set(&self, editor: gpui_component::input::Editor, lined_up: bool, (left, right): (f32, f32), cx: &App) -> gpui_component::input::Editor {
        let (size, page) = (self.cfg.preview, crate::page());
        let editor = editor.room(Edges { top: px(page.top), right: px(right), bottom: px(page.foot), left: px(left) }).line_height(px((size * 1.6).round()));
        if lined_up {
            return editor.text_size(px(crate::fonts::code_px(size)));
        }
        editor.font(Font { fallbacks: Some(crate::fonts::behind_words(cx)), ..font(crate::fonts::words_family(cx)) }).text_size(px(size))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_text_of_words_is_a_page_and_a_log_is_not() {
        assert!(is_plain(Path::new("/a/Story.txt")) && is_plain(Path::new("notes.TEXT")));
        assert!(["a.log", "a.md", "a.rs", "a.csv", "a.conf", "txt", "LICENSE"].iter().all(|p| !is_plain(Path::new(p))));
    }

    #[test]
    fn columns_made_with_spaces_are_told_from_words() {
        for words in ["", "One line.", "It was late.  She went on.\n\nNo one saw   her.\nThen it rained.\nAnd so on.", "    An indented first line of a paragraph\nand the rest of it.\n    Another one\nand its rest.", "- one\n- two\n    - three", "一、开头\n\n　　第一段的文字。\n　　第二段的文字。"] {
            assert!(!lined_up(words), "{words}");
        }
        for table in ["Name      Town\nAnn       Oslo\nBo        Rome", "a\tb\n1\t2", "+---+---+\n| a | b |\n+---+---+", "┌──┐\n│ a│\n└──┘"] {
            assert!(lined_up(table), "{table}");
        }
    }
}
