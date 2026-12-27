//! Sublime Text's keys in the file's editor, and nowhere else: what its
//! default key map (`Default (OSX).sublime-keymap`, and the Windows and
//! Linux ones off a Mac) does to the text of one view.
//! Bound under `CONTEXT`, the editor's own text, so the
//! composer, a name's field and the find card's field keep their keys,
//! and a key the window has (⌘L, ⌘E, ⌘K) is the editor's while the
//! keyboard is in it. The find card has Find Next and Find Previous of
//! its own (the vendored `SearchPanel`).
//!
//! The commands used most have their keys in `shortcuts.rs`, where
//! Settings, Shortcuts, changes them; the rest are bound here.
//!
//! Each does what it does at every caret there is (`at_each_caret`).
//!
//! What needs a project (⌘P, ⌘R, ⇧⌘F), panes, builds, macros or bookmarks
//! is not here: the editor has one file. ⇧⌘V stays the
//! window's, rendered or raw, not Sublime's Paste and Indent.

use std::ops::Range;

use gpui::{actions, AnyElement, Context, InteractiveElement as _, IntoElement as _, KeyBinding, ParentElement as _, Styled as _, Window, div, point, px};
use gpui_base::input::{together, CaretEdit};
use gpui_base::words;
use gpui_component::input::{DeleteToBeginningOfLine, DeleteToEndOfLine};

use crate::pane::Pane;

actions!(
    sublime,
    [
        FindNext,
        FindPrevious,
        UseSelectionForFind,
        FindUnder,
        FindUnderPrevious,
        FindUnderExpand,
        SkipNext,
        AllMatches,
        CaretAbove,
        CaretBelow,
        ExpandToLine,
        ExpandToLineUp,
        DeleteLine,
        InsertLineAfter,
        InsertLineBefore,
        SwapLineUp,
        SwapLineDown,
        DuplicateLine,
        JoinLines,
        ToggleComment,
        ToggleBlockComment,
        UpperCase,
        LowerCase,
        JumpToBracket,
        ExpandToBrackets,
        Transpose,
        ShowAtCenter,
        ScrollLineUp,
        ScrollLineDown,
        SortLines,
        SortLinesCaseSensitive,
        SubwordLeft,
        SubwordRight,
        SelectSubwordLeft,
        SelectSubwordRight,
        DeleteSubwordLeft,
        DeleteSubwordRight,
        Fold,
        Unfold,
        UnfoldAll,
        ToggleCode,
        GoToLine,
        ParagraphUp,
        ParagraphDown,
        SelectParagraphUp,
        SelectParagraphDown,
    ]
);

/// The key context the editor's text stands in (`sublime_wrap`). No field of
/// the pane's own stands in it: heard in the find's, ⌘↩ put a line in the file
/// and ⌃⇧K took one out of it.
pub const CONTEXT: &str = "FileEditor > Input";

/// Sublime Text's keys that do not change. Those of its commands used
/// most are Settings, Shortcuts' (`shortcuts::EDITOR`), bound there.
pub fn bindings() -> Vec<KeyBinding> {
    let c = Some(CONTEXT);
    // Not Sublime's: Slack's, as the composer and the rendered editor
    // have it, in a markdown file.
    let code = KeyBinding::new("secondary-shift-c", ToggleCode, c);
    #[cfg(target_os = "macos")]
    let keys = vec![
        KeyBinding::new("cmd-g", FindNext, c),
        KeyBinding::new("cmd-shift-g", FindPrevious, c),
        KeyBinding::new("cmd-alt-g", FindUnder, c),
        KeyBinding::new("cmd-alt-shift-g", FindUnderPrevious, c),
        KeyBinding::new("cmd-k cmd-d", SkipNext, c),
        KeyBinding::new("cmd-alt-l", ExpandToLineUp, c),
        KeyBinding::new("ctrl-shift-m", ExpandToBrackets, c),
        KeyBinding::new("ctrl-t", Transpose, c),
        KeyBinding::new("ctrl-l", ShowAtCenter, c),
        KeyBinding::new("cmd-k cmd-c", ShowAtCenter, c),
        KeyBinding::new("ctrl-alt-up", ScrollLineUp, c),
        KeyBinding::new("ctrl-alt-down", ScrollLineDown, c),
        KeyBinding::new("ctrl-f5", SortLinesCaseSensitive, c),
        KeyBinding::new("ctrl-left", SubwordLeft, c),
        KeyBinding::new("ctrl-right", SubwordRight, c),
        KeyBinding::new("ctrl-alt-left", SubwordLeft, c),
        KeyBinding::new("ctrl-alt-right", SubwordRight, c),
        KeyBinding::new("ctrl-shift-left", SelectSubwordLeft, c),
        KeyBinding::new("ctrl-shift-right", SelectSubwordRight, c),
        KeyBinding::new("ctrl-alt-shift-left", SelectSubwordLeft, c),
        KeyBinding::new("ctrl-alt-shift-right", SelectSubwordRight, c),
        KeyBinding::new("ctrl-backspace", DeleteSubwordLeft, c),
        KeyBinding::new("ctrl-delete", DeleteSubwordRight, c),
        KeyBinding::new("cmd-k cmd-0", UnfoldAll, c),
        KeyBinding::new("cmd-k cmd-j", UnfoldAll, c),
        KeyBinding::new("cmd-k cmd-k", DeleteToEndOfLine, c),
        KeyBinding::new("ctrl-k", DeleteToEndOfLine, c),
        KeyBinding::new("cmd-k cmd-backspace", DeleteToBeginningOfLine, c),
        KeyBinding::new("cmd-y", gpui_component::input::Redo, c),
        // The Mac's own, as in the rendered editor.
        KeyBinding::new("alt-up", ParagraphUp, c),
        KeyBinding::new("alt-down", ParagraphDown, c),
        KeyBinding::new("alt-shift-up", SelectParagraphUp, c),
        KeyBinding::new("alt-shift-down", SelectParagraphDown, c),
    ];
    // Sublime Text's own keys on Windows and Linux, where the two maps
    // agree on every one of these.
    #[cfg(not(target_os = "macos"))]
    let keys = vec![
        KeyBinding::new("f3", FindNext, c),
        KeyBinding::new("shift-f3", FindPrevious, c),
        KeyBinding::new("ctrl-f3", FindUnder, c),
        KeyBinding::new("ctrl-shift-f3", FindUnderPrevious, c),
        KeyBinding::new("ctrl-k ctrl-d", SkipNext, c),
        KeyBinding::new("alt-l", ExpandToLineUp, c),
        KeyBinding::new("ctrl-shift-m", ExpandToBrackets, c),
        KeyBinding::new("ctrl-t", Transpose, c),
        KeyBinding::new("ctrl-k ctrl-c", ShowAtCenter, c),
        KeyBinding::new("ctrl-up", ScrollLineUp, c),
        KeyBinding::new("ctrl-down", ScrollLineDown, c),
        KeyBinding::new("ctrl-f9", SortLinesCaseSensitive, c),
        KeyBinding::new("alt-left", SubwordLeft, c),
        KeyBinding::new("alt-right", SubwordRight, c),
        KeyBinding::new("alt-shift-left", SelectSubwordLeft, c),
        KeyBinding::new("alt-shift-right", SelectSubwordRight, c),
        KeyBinding::new("ctrl-k ctrl-0", UnfoldAll, c),
        KeyBinding::new("ctrl-k ctrl-j", UnfoldAll, c),
        KeyBinding::new("ctrl-k ctrl-k", DeleteToEndOfLine, c),
        KeyBinding::new("ctrl-shift-delete", DeleteToEndOfLine, c),
        KeyBinding::new("ctrl-k ctrl-backspace", DeleteToBeginningOfLine, c),
        KeyBinding::new("ctrl-shift-backspace", DeleteToBeginningOfLine, c),
    ];
    let mut keys = keys;
    keys.push(code);
    // The next of what was looked for, in the rendered editor too.
    let live = Some(crate::live::LIVE_CONTEXT);
    let (next, previous) = if cfg!(target_os = "macos") { ("cmd-g", "cmd-shift-g") } else { ("f3", "shift-f3") };
    keys.extend([KeyBinding::new(next, FindNext, live), KeyBinding::new(previous, FindPrevious, live)]);
    keys.push(KeyBinding::new("secondary-k secondary-d", SkipNext, live));
    keys
}

/// A change to the text: these bytes become these, and then this is
/// selected, in the new text.
#[derive(Debug, PartialEq)]
pub struct Edit {
    pub(crate) range: Range<usize>,
    pub(crate) with: String,
    pub(crate) select: Range<usize>,
}

/// A range of a text as one of the same text with plain line breaks, and
/// back: the commands here work on lines that end in `\n`, and a file that
/// writes its breaks several ways keeps them as they are (`file_core::coding`).
pub(crate) fn plain_range(text: &str, range: &Range<usize>) -> Range<usize> {
    if !text.contains('\r') {
        return range.clone();
    }
    file_core::coding::plain_place(text, range.start)..file_core::coding::plain_place(text, range.end)
}

pub(crate) fn own_range(text: &str, range: &Range<usize>) -> Range<usize> {
    if !text.contains('\r') {
        return range.clone();
    }
    file_core::coding::own_place(text, range.start)..file_core::coding::own_place(text, range.end)
}

/// `make` on a text whose line breaks are not all plain: the lines it leaves
/// alone keep their own.
fn edit_with_ends(text: &str, sel: Range<usize>, make: impl FnOnce(&str, Range<usize>) -> Option<Edit>) -> Option<Edit> {
    if !text.contains('\r') {
        return make(text, sel);
    }
    let plain = file_core::coding::plain_ends(text);
    let edit = make(&plain, plain_range(text, &sel))?;
    let now = file_core::coding::keep_ends(text, &format!("{}{}{}", &plain[..edit.range.start], edit.with, &plain[edit.range.end..]));
    let select = own_range(&now, &edit.select);
    let (range, with) = crate::pane::difference(text, &now).unwrap_or((sel.start..sel.start, String::new()));
    Some(Edit { range, with, select })
}

/// A command that takes one selection asked of each of several, as they are to be
/// made at once. With `lines` it is one of whole lines, and selections on lines
/// beside each other are one to it: three lines go up past the one over them, and
/// not each past the next.
fn at_each_caret(text: &str, carets: &[(Range<usize>, bool)], lines: bool, make: &dyn Fn(&str, Range<usize>) -> Option<Edit>) -> Vec<Option<CaretEdit>> {
    if !lines {
        return carets.iter().map(|(sel, _)| make(text, sel.clone()).map(|e| CaretEdit { changes: by_line(text, e.range, e.with), select: e.select })).collect();
    }
    let mut order: Vec<usize> = (0..carets.len()).collect();
    order.sort_by_key(|&i| carets[i].0.start);
    let mut out = vec![None; carets.len()];
    let mut blocks: Vec<(Vec<usize>, Range<usize>, usize)> = Vec::new();
    for i in order {
        let sel = &carets[i].0;
        let (first, last) = lines_of(text, sel);
        match blocks.last_mut().filter(|(_, _, end)| first <= *end + 1) {
            Some((own, whole, end)) => {
                own.push(i);
                whole.end = whole.end.max(sel.end);
                *end = last.max(*end);
            }
            None => blocks.push((vec![i], sel.clone(), last)),
        }
    }
    for (own, whole, _) in blocks {
        let Some(edit) = make(text, whole.clone()) else { continue };
        // Lines that went as they were have their carets where they stood in them.
        let went = edit.with.len() == edit.range.len() && edit.select.len() == whole.len();
        let by = edit.select.start as isize - whole.start as isize;
        for i in own {
            let sel = &carets[i].0;
            let select = if went { sel.start.saturating_add_signed(by)..sel.end.saturating_add_signed(by) } else { edit.select.clone() };
            out[i] = Some(CaretEdit::one(edit.range.clone(), edit.with.clone(), select));
        }
    }
    out
}

/// A change of a stretch as those of its lines, where it leaves as many: two
/// carets on one line then ask for the same, and each stays by its letters.
fn by_line(text: &str, range: Range<usize>, with: String) -> Vec<(Range<usize>, String)> {
    let was = &text[range.clone()];
    if !was.contains('\n') || was.matches('\n').count() != with.matches('\n').count() {
        return vec![(range, with)];
    }
    let mut at = range.start;
    was.split('\n')
        .zip(with.split('\n'))
        .filter_map(|(was, now)| {
            let from = at;
            at += was.len() + 1;
            crate::pane::difference(was, now).map(|(r, put)| (from + r.start..from + r.end, put))
        })
        .collect()
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |i| i + 1)
}

fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |i| at + i)
}

/// The whole lines the selection touches, from the first's start to the
/// last's end, its line break not taken: a selection that ends at a
/// line's start does not take that line.
fn lines_of(text: &str, sel: &Range<usize>) -> (usize, usize) {
    let end = if sel.end > sel.start && sel.end == line_start(text, sel.end) { sel.end - 1 } else { sel.end };
    (line_start(text, sel.start), line_end(text, end.max(sel.start)))
}

fn indent_of(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// The word the caret is in or next to; empty where there is none.
fn word_at(text: &str, at: usize) -> Range<usize> {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    let word = words::around(&text[start..end], at - start);
    start + word.start..start + word.end
}

/// What is selected, or the word the caret is in: what Sublime Text's
/// commands of a word take with nothing selected.
fn selection_or_word(text: &str, sel: &Range<usize>) -> Range<usize> {
    if sel.is_empty() { word_at(text, sel.start) } else { sel.clone() }
}

/// ⌥↑ and ⌥↓: the line's start or its end, and from there that of the next line
/// with words that way, as a Mac's text goes by the paragraph.
pub fn paragraph_edge(text: &str, at: usize, down: bool) -> usize {
    let blank = |a: usize, b: usize| text[a..b].trim().is_empty();
    if down {
        let mut end = line_end(text, at);
        if at < end && !blank(at, end) {
            return end;
        }
        while end < text.len() {
            let from = end + 1;
            end = line_end(text, from);
            if !blank(from, end) {
                return end;
            }
        }
        text.len()
    } else {
        let mut start = line_start(text, at);
        if at > start && !blank(start, at) {
            return start;
        }
        while start > 0 {
            let to = start - 1;
            start = line_start(text, to);
            if !blank(start, to) {
                return start;
            }
        }
        0
    }
}

/// What is selected dropped at `to`, taken from where it was or with `copy` once
/// more. None where it is already.
pub fn dropped(text: &str, sel: Range<usize>, to: usize, copy: bool) -> Option<Edit> {
    if sel.is_empty() || (sel.start..=sel.end).contains(&to) {
        return None;
    }
    let words = text[sel.clone()].to_string();
    if copy {
        let select = to..to + words.len();
        return Some(Edit { range: to..to, with: words, select });
    }
    Some(if to < sel.start {
        let select = to..to + words.len();
        Edit { range: to..sel.end, with: format!("{words}{}", &text[to..sel.start]), select }
    } else {
        let at = to - words.len();
        Edit { range: sel.start..to, with: format!("{}{words}", &text[sel.end..to]), select: at..to }
    })
}

/// What is selected in the code editor, held by the pointer: where the press
/// was, and once it has gone from there the byte it would go to.
#[derive(Default)]
pub(crate) struct Carried {
    held: Option<(gpui::Point<gpui::Pixels>, Option<usize>)>,
    edge: gpui_component::scroll::AutoScroll,
}

/// ⌃⇧K: the lines gone, the caret where it was across the line under.
pub fn delete_line(text: &str, sel: Range<usize>) -> Option<Edit> {
    if text.is_empty() {
        return None;
    }
    let (a, b) = lines_of(text, &sel);
    let column = sel.start - a;
    let range = if b < text.len() { a..b + 1 } else if a > 0 { a - 1..b } else { a..b };
    let rest = format!("{}{}", &text[..range.start], &text[range.end..]);
    let at = line_start(&rest, range.start.min(rest.len()));
    let caret = (at + column).min(line_end(&rest, at));
    Some(Edit { range, with: String::new(), select: caret..caret })
}

/// ⌘↩ and ⇧⌘↩: a new line under the caret's, or over it, at its indent.
pub fn insert_line(text: &str, sel: Range<usize>, after: bool) -> Edit {
    if after {
        let at = line_end(text, sel.end);
        let indent = indent_of(&text[line_start(text, sel.end)..at]).to_string();
        let caret = at + 1 + indent.len();
        Edit { range: at..at, with: format!("\n{indent}"), select: caret..caret }
    } else {
        let at = line_start(text, sel.start);
        let indent = indent_of(&text[at..line_end(text, at)]).to_string();
        let caret = at + indent.len();
        Edit { range: at..at, with: format!("{indent}\n"), select: caret..caret }
    }
}

/// ⌃⌘↑ and ⌃⌘↓: the lines the selection touches change places with the
/// line over them, or under them, and the selection goes with them.
pub fn swap_lines(text: &str, sel: Range<usize>, up: bool) -> Option<Edit> {
    let (a, b) = lines_of(text, &sel);
    let own = &text[a..b];
    if up {
        if a == 0 {
            return None;
        }
        let p = line_start(text, a - 1);
        let by = a - p;
        Some(Edit { range: p..b, with: format!("{own}\n{}", &text[p..a - 1]), select: sel.start - by..sel.end - by })
    } else {
        if b >= text.len() {
            return None;
        }
        let n = line_end(text, b + 1);
        let by = n - b;
        Some(Edit { range: a..n, with: format!("{}\n{own}", &text[b + 1..n]), select: sel.start + by..sel.end + by })
    }
}

/// ⇧⌘D: what is selected once more after it, or with nothing selected
/// the line, the caret going down onto the copy.
pub fn duplicate(text: &str, sel: Range<usize>) -> Edit {
    if !sel.is_empty() {
        let copy = text[sel.clone()].to_string();
        return Edit { range: sel.end..sel.end, with: copy, select: sel };
    }
    let (a, b) = lines_of(text, &sel);
    let by = b - a + 1;
    Edit { range: b..b, with: format!("\n{}", &text[a..b]), select: sel.start + by..sel.start + by }
}

/// ⇧⌘J: the lines selected made one, or the caret's line and the one
/// under it, each line's indent let go and a space between.
pub fn join_lines(text: &str, sel: Range<usize>) -> Option<Edit> {
    let (a, mut b) = lines_of(text, &sel);
    if !text[a..b].contains('\n') {
        if b >= text.len() {
            return None;
        }
        b = line_end(text, b + 1);
    }
    let mut lines = text[a..b].split('\n');
    let mut joined = lines.next().unwrap_or("").trim_end().to_string();
    let first = joined.len();
    for line in lines {
        let line = line.trim();
        if !line.is_empty() {
            if !joined.is_empty() {
                joined.push(' ');
            }
            joined.push_str(line);
        }
    }
    let select = if sel.is_empty() { a + first..a + first } else { a..a + joined.len() };
    Some(Edit { range: a..b, with: joined, select })
}

/// ⌘/: each line the selection touches commented, or let go of its mark
/// when every one with words on it has it. A language with no line
/// comment comments the stretch (`block_comment`).
pub fn toggle_comment(text: &str, sel: Range<usize>, mark: &str) -> Option<Edit> {
    let all = commented(text, &sel, mark)?;
    comment(text, sel, mark, all)
}

/// Whether every line with words on it that a selection touches has the mark.
/// None where no line has any.
fn commented(text: &str, sel: &Range<usize>, mark: &str) -> Option<bool> {
    let (a, b) = lines_of(text, sel);
    let mut filled = text[a..b].split('\n').filter(|l| !l.trim().is_empty()).peekable();
    filled.peek()?;
    // The mark is looked for after the indent `indent_of` sees, which is
    // where it is cut from: past any other space (a no-break space, an
    // ideographic one) the cut fell inside it.
    Some(filled.all(|l| l[indent_of(l).len()..].starts_with(mark)))
}

/// The lines given the mark, or with `all` let go of it.
fn comment(text: &str, sel: Range<usize>, mark: &str, all: bool) -> Option<Edit> {
    let (a, b) = lines_of(text, &sel);
    let block = &text[a..b];
    let filled: Vec<&str> = block.split('\n').filter(|l| !l.trim().is_empty()).collect();
    if filled.is_empty() {
        return None;
    }
    let col = filled.iter().map(|l| indent_of(l).len()).min().unwrap_or(0);
    let mut caret_shift: isize = 0;
    let caret_line = line_start(text, sel.start);
    let mut at = a;
    let lines: Vec<String> = block
        .split('\n')
        .map(|l| {
            let here = at;
            at += l.len() + 1;
            let out = if l.trim().is_empty() {
                l.to_string()
            } else if all {
                let ind = indent_of(l).len();
                let rest = &l[ind + mark.len()..];
                let rest = rest.strip_prefix(' ').unwrap_or(rest);
                let out = format!("{}{rest}", &l[..ind]);
                if here == caret_line {
                    caret_shift = out.len() as isize - l.len() as isize;
                }
                out
            } else {
                if here == caret_line {
                    caret_shift = mark.len() as isize + 1;
                }
                format!("{}{mark} {}", &l[..col], &l[col..])
            };
            out
        })
        .collect();
    let with = lines.join("\n");
    let select = if sel.is_empty() {
        let c = (sel.start as isize + caret_shift).max(caret_line as isize) as usize;
        c..c
    } else {
        a..a + with.len()
    };
    Some(Edit { range: a..b, with, select })
}

/// ⌥⌘/: what is selected, or the caret's line, put inside the language's
/// marks for a stretch, or taken out of them when it already is.
pub fn block_comment(text: &str, sel: Range<usize>, (open, close): (&str, &str)) -> Edit {
    let range = if sel.is_empty() {
        let (a, b) = lines_of(text, &sel);
        let line = &text[a..b];
        let ind = indent_of(line).len();
        // A line of spaces alone ends before its indent does.
        a + ind..a + line.trim_end().len().max(ind)
    } else {
        sel.clone()
    };
    let inner = &text[range.clone()];
    if let Some(bare) = inner.strip_prefix(open).and_then(|s| s.strip_suffix(close)) {
        let bare = bare.strip_prefix(' ').unwrap_or(bare);
        let bare = bare.strip_suffix(' ').unwrap_or(bare).to_string();
        let len = bare.len();
        return Edit { range: range.clone(), with: bare, select: range.start..range.start + len };
    }
    let with = format!("{open} {inner} {close}");
    let len = with.len();
    Edit { range: range.clone(), with, select: range.start..range.start + len }
}

/// Whether a file is markdown, where backticks make code.
fn markdown_file(path: &std::path::Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["md", "markdown", "qmd", "rmd"].contains(&e.to_ascii_lowercase().as_str()))
}

/// ⇧⌘C in a markdown file, as the composer and the rendered editor do it
/// (`live::Editor::toggle_wrap`): the code the caret or the selection is
/// in made words again; what is selected made code, or the caret's word;
/// on nothing, an empty pair to type into, and in one, the pair taken
/// away. Code is what the editor reads as code (`live::code_around`).
pub fn toggle_code(text: &str, sel: Range<usize>) -> Option<Edit> {
    let (a, b) = (sel.start.min(text.len()), sel.end.min(text.len()));
    if let Some((open, close)) = crate::live::code_around(text, a, b) {
        let shift = |p: usize| {
            if p <= open.start {
                p
            } else if p < open.end {
                open.start
            } else if p <= close.start {
                p - open.len()
            } else if p < close.end {
                close.start - open.len()
            } else {
                p - open.len() - close.len()
            }
        };
        return Some(Edit { range: open.start..close.end, with: text[open.end..close.start].to_string(), select: shift(a)..shift(b) });
    }
    if a != b {
        let picked = &text[a..b];
        let (ta, tb) = (a + picked.len() - picked.trim_start().len(), b - (picked.len() - picked.trim_end().len()));
        if ta >= tb {
            return None;
        }
        return Some(Edit { range: ta..tb, with: format!("`{}`", &text[ta..tb]), select: ta + 1..tb + 1 });
    }
    let word = word_at(text, a);
    if word.start < word.end {
        return Some(Edit { range: word.clone(), with: format!("`{}`", &text[word]), select: a + 1..a + 1 });
    }
    if text[..a].ends_with('`') && text[a..].starts_with('`') {
        return Some(Edit { range: a - 1..a + 1, with: String::new(), select: a - 1..a - 1 });
    }
    Some(Edit { range: a..a, with: "``".to_string(), select: a + 1..a + 1 })
}

/// ⌘K ⌘U and ⌘K ⌘L: what is selected, or the caret's word, in capitals or
/// in small letters, and selected.
pub fn change_case(text: &str, sel: Range<usize>, upper: bool) -> Option<Edit> {
    let range = selection_or_word(text, &sel);
    if range.is_empty() {
        return None;
    }
    let with = if upper { text[range.clone()].to_uppercase() } else { text[range.clone()].to_lowercase() };
    let len = with.len();
    Some(Edit { range: range.clone(), with, select: range.start..range.start + len })
}

const OPENS: &str = "([{";
const CLOSES: &str = ")]}";

/// The pair of brackets around `at`, nearest first: the open's offset and
/// the close's.
fn enclosing(text: &str, from: usize, to: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut depth = [0i32; 3];
    let mut open = None;
    for i in (0..from).rev() {
        let c = bytes[i] as char;
        if let Some(k) = CLOSES.find(c) {
            depth[k] += 1;
        } else if let Some(k) = OPENS.find(c) {
            if depth[k] == 0 {
                open = Some((i, k));
                break;
            }
            depth[k] -= 1;
        }
    }
    let (o, k) = open?;
    let mut d = 0i32;
    for (i, &b) in bytes.iter().enumerate().skip(to) {
        let c = b as char;
        if c == OPENS.as_bytes()[k] as char {
            d += 1;
        } else if c == CLOSES.as_bytes()[k] as char {
            if d == 0 {
                return Some((o, i));
            }
            d -= 1;
        }
    }
    None
}

/// The bracket matching the one at `at` (`at` or just before it).
fn matching(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    for i in [at, at.wrapping_sub(1)] {
        let Some(&b) = bytes.get(i) else { continue };
        let c = b as char;
        if let Some(k) = OPENS.find(c) {
            return enclosing(text, i + 1, i + 1).filter(|(o, _)| *o == i).map(|(_, close)| close).or_else(|| {
                let (open, close) = (OPENS.as_bytes()[k], CLOSES.as_bytes()[k]);
                let mut d = 0;
                for (j, &x) in bytes.iter().enumerate().skip(i + 1) {
                    if x == open {
                        d += 1;
                    } else if x == close {
                        if d == 0 {
                            return Some(j);
                        }
                        d -= 1;
                    }
                }
                None
            });
        }
        if CLOSES.find(c).is_some() {
            return enclosing(text, i, i).filter(|(_, close)| *close == i).map(|(o, _)| o);
        }
    }
    None
}

/// ⌃M: on a bracket, the caret to its pair; inside brackets, to the one
/// that closes them.
pub fn jump_to_bracket(text: &str, at: usize) -> Option<usize> {
    matching(text, at).or_else(|| enclosing(text, at, at).map(|(_, close)| close))
}

/// ⌃⇧M: what the nearest brackets around the selection hold, then with
/// each press the next brackets out.
pub fn expand_to_brackets(text: &str, sel: Range<usize>) -> Option<Range<usize>> {
    let (mut from, mut to) = (sel.start, sel.end);
    loop {
        let (o, c) = enclosing(text, from, to)?;
        let inside = o + 1..c;
        if inside != sel && inside.start <= sel.start && inside.end >= sel.end {
            return Some(inside);
        }
        if (o..c + 1) != sel && o <= sel.start && c + 1 >= sel.end && inside == sel {
            return Some(o..c + 1);
        }
        (from, to) = (o, c + 1);
    }
}

/// ⌃T: the characters either side of the caret change places, the two
/// before it at a line's end.
pub fn transpose(text: &str, at: usize) -> Option<Edit> {
    let before: Vec<(usize, char)> = text[..at].char_indices().rev().take(2).collect();
    let after = text[at..].chars().next().filter(|c| *c != '\n');
    let (start, a, b) = match (before.first(), after) {
        (Some(&(i, prev)), Some(next)) if prev != '\n' => (i, prev, next),
        (Some(&(_, last)), None) => match before.get(1) {
            Some(&(i, first)) if first != '\n' && last != '\n' => (i, first, last),
            _ => return None,
        },
        _ => return None,
    };
    let end = start + a.len_utf8() + b.len_utf8();
    Some(Edit { range: start..end, with: format!("{b}{a}"), select: end..end })
}

/// F5 and ⌃F5: the lines selected in order, or every line of the file
/// with nothing selected.
pub fn sort_lines(text: &str, sel: Range<usize>, case_sensitive: bool) -> Option<Edit> {
    let (a, b) = if sel.is_empty() { (0, text.trim_end_matches('\n').len()) } else { lines_of(text, &sel) };
    let mut lines: Vec<&str> = text[a..b].split('\n').collect();
    if lines.len() < 2 {
        return None;
    }
    if case_sensitive {
        lines.sort();
    } else {
        lines.sort_by_key(|l| l.to_lowercase());
    }
    let with = lines.join("\n");
    let len = with.len();
    Some(Edit { range: a..b, with, select: if sel.is_empty() { sel } else { a..a + len } })
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Upper,
    Lower,
    Digit,
    Other,
}

fn kind(c: char) -> Kind {
    if c.is_uppercase() {
        Kind::Upper
    } else if c.is_alphabetic() {
        Kind::Lower
    } else if c.is_numeric() {
        Kind::Digit
    } else {
        Kind::Other
    }
}

/// Where the part of a word after `at` ends, as Sublime Text's subwords
/// go: `fooBarBaz` stops after `foo` and `Bar`, `HTTPServer` after
/// `HTTP`, a run of digits on its own, and what is not a letter or a
/// digit (an underscore, a space, a sign) passed over first.
pub fn subword_end(text: &str, at: usize) -> usize {
    let chars: Vec<(usize, char)> = text[at..].char_indices().map(|(i, c)| (at + i, c)).collect();
    let mut i = 0;
    while i < chars.len() && kind(chars[i].1) == Kind::Other {
        i += 1;
    }
    if i >= chars.len() {
        return text.len();
    }
    let first = kind(chars[i].1);
    if words::unspaced(chars[i].1) {
        let run = words::unspaced_run(text, chars[i].0);
        return run.start + words::end_after(&text[run.clone()], chars[i].0 - run.start);
    }
    i += 1;
    match first {
        Kind::Upper => {
            if i < chars.len() && kind(chars[i].1) == Kind::Lower {
                while i < chars.len() && kind(chars[i].1) == Kind::Lower {
                    i += 1;
                }
            } else {
                while i < chars.len() && kind(chars[i].1) == Kind::Upper {
                    if chars.get(i + 1).is_some_and(|(_, c)| kind(*c) == Kind::Lower) {
                        break;
                    }
                    i += 1;
                }
            }
        }
        k => {
            while i < chars.len() && kind(chars[i].1) == k {
                i += 1;
            }
        }
    }
    chars.get(i).map_or(text.len(), |(o, _)| *o)
}

/// Where the part of a word before `at` begins: `subword_end` the other
/// way.
pub fn subword_start(text: &str, at: usize) -> usize {
    let chars: Vec<(usize, char)> = text[..at].char_indices().collect();
    let mut i = chars.len();
    while i > 0 && kind(chars[i - 1].1) == Kind::Other {
        i -= 1;
    }
    if i == 0 {
        return 0;
    }
    let last = kind(chars[i - 1].1);
    if words::unspaced(chars[i - 1].1) {
        let end = chars[i - 1].0 + chars[i - 1].1.len_utf8();
        let run = words::unspaced_run(text, end);
        return run.start + words::start_before(&text[run.clone()], end - run.start);
    }
    i -= 1;
    match last {
        Kind::Lower => {
            while i > 0 && kind(chars[i - 1].1) == Kind::Lower {
                i -= 1;
            }
            if i > 0 && kind(chars[i - 1].1) == Kind::Upper {
                i -= 1;
            }
        }
        k => {
            while i > 0 && kind(chars[i - 1].1) == k {
                i -= 1;
            }
        }
    }
    chars[i].0
}

/// ⌘L: the selection to whole lines, its line break with it, and at each
/// press one line more; ⌘⌥L the same upward.
pub fn expand_to_line(text: &str, sel: Range<usize>, up: bool) -> Range<usize> {
    let (a, b) = lines_of(text, &sel);
    let whole = a..(b + 1).min(text.len());
    if up {
        if sel == whole && a > 0 {
            return line_start(text, a - 1)..whole.end;
        }
        return whole;
    }
    if sel == whole && whole.end < text.len() {
        return a..(line_end(text, whole.end) + 1).min(text.len());
    }
    whole
}

const LF: ropey::LineType = ropey::LineType::LF;

type State = gpui_component::input::EditorState;

/// Where the view of a code editor is before a change: how far it is scrolled,
/// the first line in it and how far down that stands, and how many lines there
/// are.
pub(crate) struct Stood {
    at: gpui::Point<gpui::Pixels>,
    first: usize,
    top: gpui::Pixels,
    lines: usize,
}

impl Stood {
    pub(crate) fn of(s: &State) -> Option<Stood> {
        let first = s.visible_row_range()?.start;
        Some(Stood { at: s.scroll_offset(), first, top: s.line_top(first)?.0, lines: s.text().len_lines(LF) })
    }

    /// After it, the view stays where it was while any of what is chosen is in
    /// sight (`sight.rs`); a caret is followed as by any key.
    pub(crate) fn hold(self, s: &mut State, cx: &mut Context<State>) {
        let sel = s.selected_range();
        if sel.is_empty() {
            return;
        }
        let text = s.text();
        let row = |at: usize| text.byte_to_line_idx(at.min(text.len()), LF);
        let (Some((from, room)), Some((to, _)), Some(line)) = (s.line_top(row(sel.start)), s.line_top(row(sel.end)), s.line_height()) else { return };
        // As many lines as there were, some of them wrapped over more rows: the
        // first one read stays the first.
        let went = if text.len_lines(LF) == self.lines { s.line_top(self.first).map_or(px(0.), |(top, _)| top - self.top) } else { px(0.) };
        let y = self.at.y - went;
        let f = |p: gpui::Pixels| f64::from(f32::from(p));
        if crate::sight::seen(f(from), f(to + line), -f(y), f(room)) {
            s.set_scroll_offset(point(self.at.x, y), cx);
        }
    }
}

/// A change made in the code editor, one step of undo.
pub(crate) fn put(s: &mut State, edit: Edit, window: &mut Window, cx: &mut Context<State>) {
    let stood = Stood::of(s);
    s.replace_bytes(edit.range, &edit.with, edit.select.end, window, cx);
    s.set_selected_range(edit.select, cx);
    if let Some(stood) = stood {
        stood.hold(s, cx);
    }
}

impl Pane {
    /// The editor's element, set in the context the keys are bound
    /// under, with what each does.
    pub fn sublime_wrap(&self, editor: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        div()
            .key_context("FileEditor")
            .size_full()
            // What is selected is taken up by a press on it, before the editor
            // hears the press, which would let it go.
            .capture_any_mouse_down(cx.listener(|this, e: &gpui::MouseDownEvent, window, cx| {
                if this.take_up(e, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, _, cx| this.carry(e, cx)))
            .capture_any_mouse_up(cx.listener(|this, e: &gpui::MouseUpEvent, window, cx| {
                if this.put_down(e, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_mouse_up_out(gpui::MouseButton::Left, cx.listener(|this, e: &gpui::MouseUpEvent, window, cx| {
                this.put_down(e, window, cx);
            }))
            // A list and a quote go on as they do on the rendered side
            // (`Pane::raw_item`); anywhere else the key is the editor's.
            .capture_action(cx.listener(|this, e: &gpui_component::input::Enter, window, cx| {
                if !e.secondary && !e.shift && this.raw_item(false, |e, cx| e.go_on(cx), window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &gpui_component::input::IndentInline, window, cx| {
                if this.raw_item(true, |e, cx| e.make(crate::live::Make::Indent, cx), window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &gpui_component::input::OutdentInline, window, cx| {
                if this.raw_item(true, |e, cx| e.make(crate::live::Make::Outdent, cx), window, cx) {
                    cx.stop_propagation();
                }
            }))
            // The editor's own, with the view held after them.
            .capture_action(cx.listener(|this, _: &gpui_component::input::Undo, window, cx| {
                this.raw_history(false, window, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &gpui_component::input::Redo, window, cx| {
                this.raw_history(true, window, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &gpui_component::input::Paste, window, cx| {
                if this.raw_link(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|this, _: &FindNext, _, cx| this.sublime_find(true, false, cx)))
            .on_action(cx.listener(|this, _: &FindPrevious, _, cx| this.sublime_find(false, false, cx)))
            .on_action(cx.listener(|this, _: &FindUnder, _, cx| this.sublime_find(true, true, cx)))
            .on_action(cx.listener(|this, _: &FindUnderPrevious, _, cx| this.sublime_find(false, true, cx)))
            .on_action(cx.listener(|this, _: &UseSelectionForFind, _, cx| {
                this.sublime_slurp(cx);
            }))
            // The word first, then at each press the next place it is, with a
            // caret there too; ⌘G goes on with it alone.
            .on_action(cx.listener(|this, _: &FindUnderExpand, _, cx| this.sublime_carets(|s, cx| _ = s.select_next_alike(false, cx), cx)))
            .on_action(cx.listener(|this, _: &SkipNext, _, cx| this.sublime_carets(|s, cx| _ = s.select_next_alike(true, cx), cx)))
            .on_action(cx.listener(|this, _: &AllMatches, _, cx| this.sublime_carets(|s, cx| _ = s.select_every_alike(cx), cx)))
            .on_action(cx.listener(|this, _: &CaretAbove, _, cx| this.sublime_beside(false, cx)))
            .on_action(cx.listener(|this, _: &CaretBelow, _, cx| this.sublime_beside(true, cx)))
            .on_action(cx.listener(|this, _: &ExpandToLine, _, cx| this.sublime_select(|text, sel| Some(expand_to_line(text, sel, false)), cx)))
            .on_action(cx.listener(|this, _: &ExpandToLineUp, _, cx| this.sublime_select(|text, sel| Some(expand_to_line(text, sel, true)), cx)))
            .on_action(cx.listener(|this, _: &DeleteLine, window, cx| this.sublime_lines(delete_line, window, cx)))
            .on_action(cx.listener(|this, _: &InsertLineAfter, window, cx| this.sublime_edit(|t, s| Some(insert_line(t, s, true)), window, cx)))
            .on_action(cx.listener(|this, _: &InsertLineBefore, window, cx| this.sublime_edit(|t, s| Some(insert_line(t, s, false)), window, cx)))
            .on_action(cx.listener(|this, _: &SwapLineUp, window, cx| this.sublime_lines(|t, s| swap_lines(t, s, true), window, cx)))
            .on_action(cx.listener(|this, _: &SwapLineDown, window, cx| this.sublime_lines(|t, s| swap_lines(t, s, false), window, cx)))
            .on_action(cx.listener(|this, _: &DuplicateLine, window, cx| this.sublime_edit(|t, s| Some(duplicate(t, s)), window, cx)))
            .on_action(cx.listener(|this, _: &JoinLines, window, cx| this.sublime_lines(join_lines, window, cx)))
            .on_action(cx.listener(|this, _: &ToggleComment, window, cx| {
                let Some(path) = this.editor.as_ref().map(|ed| ed.path.clone()) else { return };
                match crate::editing::comment_marks(&path) {
                    (Some(mark), _) => {
                        // All of them commented, or none, whatever each was.
                        let Some((text, carets)) = this.sublime_sels(cx) else { return };
                        let plain = file_core::coding::plain_ends(&text);
                        let all = carets.iter().filter_map(|(sel, _)| commented(&plain, &plain_range(&text, sel), mark)).all(|had| had);
                        this.sublime_edit(|t, s| comment(t, s, mark, all), window, cx)
                    }
                    (None, Some(marks)) => this.sublime_edit(|t, s| Some(block_comment(t, s, marks)), window, cx),
                    (None, None) => {}
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleBlockComment, window, cx| {
                let Some(path) = this.editor.as_ref().map(|ed| ed.path.clone()) else { return };
                if let (_, Some(marks)) = crate::editing::comment_marks(&path) {
                    this.sublime_edit(|t, s| Some(block_comment(t, s, marks)), window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &UpperCase, window, cx| this.sublime_edit(|t, s| change_case(t, s, true), window, cx)))
            .on_action(cx.listener(|this, _: &ToggleCode, window, cx| {
                if this.editor.as_ref().is_some_and(|ed| markdown_file(&ed.path)) {
                    this.sublime_edit(toggle_code, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &LowerCase, window, cx| this.sublime_edit(|t, s| change_case(t, s, false), window, cx)))
            .on_action(cx.listener(|this, _: &JumpToBracket, _, cx| this.sublime_select(|t, s| jump_to_bracket(t, s.start).map(|at| at..at), cx)))
            .on_action(cx.listener(|this, _: &ExpandToBrackets, _, cx| this.sublime_select(expand_to_brackets, cx)))
            .on_action(cx.listener(|this, _: &Transpose, window, cx| this.sublime_edit(|t, s| s.is_empty().then(|| transpose(t, s.start)).flatten(), window, cx)))
            .on_action(cx.listener(|this, _: &SortLines, window, cx| this.sublime_lines(|t, s| sort_lines(t, s, false), window, cx)))
            .on_action(cx.listener(|this, _: &SortLinesCaseSensitive, window, cx| this.sublime_lines(|t, s| sort_lines(t, s, true), window, cx)))
            .on_action(cx.listener(|this, _: &SubwordLeft, _, cx| this.sublime_move(false, false, cx)))
            .on_action(cx.listener(|this, _: &SubwordRight, _, cx| this.sublime_move(true, false, cx)))
            .on_action(cx.listener(|this, _: &SelectSubwordLeft, _, cx| this.sublime_move(false, true, cx)))
            .on_action(cx.listener(|this, _: &SelectSubwordRight, _, cx| this.sublime_move(true, true, cx)))
            .on_action(cx.listener(|this, _: &ParagraphUp, _, cx| this.sublime_paragraph(false, false, cx)))
            .on_action(cx.listener(|this, _: &ParagraphDown, _, cx| this.sublime_paragraph(true, false, cx)))
            .on_action(cx.listener(|this, _: &SelectParagraphUp, _, cx| this.sublime_paragraph(false, true, cx)))
            .on_action(cx.listener(|this, _: &SelectParagraphDown, _, cx| this.sublime_paragraph(true, true, cx)))
            .on_action(cx.listener(|this, _: &DeleteSubwordLeft, window, cx| this.sublime_edit(|t, s| (s.is_empty() && s.start > 0).then(|| { let a = subword_start(t, s.start); Edit { range: a..s.start, with: String::new(), select: a..a } }), window, cx)))
            .on_action(cx.listener(|this, _: &DeleteSubwordRight, window, cx| this.sublime_edit(|t, s| (s.is_empty() && s.start < t.len()).then(|| Edit { range: s.start..subword_end(t, s.start), with: String::new(), select: s.start..s.start }), window, cx)))
            .on_action(cx.listener(|this, _: &ShowAtCenter, _, cx| this.sublime_scroll(None, cx)))
            .on_action(cx.listener(|this, _: &ScrollLineUp, _, cx| this.sublime_scroll(Some(1.), cx)))
            .on_action(cx.listener(|this, _: &ScrollLineDown, _, cx| this.sublime_scroll(Some(-1.), cx)))
            .on_action(cx.listener(|this, _: &Fold, _, cx| this.sublime_fold(Some(true), cx)))
            .on_action(cx.listener(|this, _: &Unfold, _, cx| this.sublime_fold(Some(false), cx)))
            .on_action(cx.listener(|this, _: &UnfoldAll, _, cx| this.sublime_fold(None, cx)))
            .child(editor)
            .children(self.carried_caret(cx))
            .into_any_element()
    }

    fn take_up(&mut self, e: &gpui::MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(state) = self.editor.as_ref().filter(|ed| ed.saved.is_some()).map(|ed| ed.state.clone()) else { return false };
        let on = {
            let s = state.read(cx);
            // Of several, a press lets them go or puts one more.
            if s.caret_count() > 1 {
                return false;
            }
            let (sel, at) = (s.selected_range(), s.offset_at(e.position));
            // On its letters: past a line's end the nearest place is that end.
            let near = s.range_to_bounds(&(at..at)).is_some_and(|b| {
                let x = f32::from(e.position.x - b.left());
                e.position.y >= b.top() - px(4.) && e.position.y <= b.bottom() + px(4.) && x <= 5. && (at != sel.start || x >= -5.)
            });
            near && !sel.is_empty() && (sel.start..=sel.end).contains(&at)
        };
        if !on || e.button != gpui::MouseButton::Left || e.click_count > 1 || e.modifiers.shift {
            return false;
        }
        self.carried.held = Some((e.position, None));
        state.update(cx, |s, cx| s.focus(window, cx));
        true
    }

    fn carry(&mut self, e: &gpui::MouseMoveEvent, cx: &mut Context<Self>) {
        let Some((from, to)) = self.carried.held.filter(|_| e.pressed_button == Some(gpui::MouseButton::Left)) else { return };
        if to.is_none() && crate::links::stayed(from, e.position) {
            return;
        }
        self.carry_at(e.position, cx);
        // Held by an edge, the text goes on under it.
        let delta = gpui_component::scroll::AutoScroll::compute_delta(e.position.y, self.editor_at.get());
        self.carried.edge.last_drag_position = Some(e.position);
        self.carried.edge.set(delta, cx, |delta, this: &mut Pane, cx| {
            let (Some(at), Some(state)) = (this.carried.edge.last_drag_position, this.editor.as_ref().map(|ed| ed.state.clone())) else { return this.carried.edge.stop() };
            state.update(cx, |s, cx| {
                let (now, room) = (s.scroll_offset(), s.scroll_room().1);
                s.set_scroll_offset(point(now.x, (now.y - delta).clamp(-room, px(0.))), cx);
            });
            this.carry_at(at, cx);
        });
    }

    fn carry_at(&mut self, at: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        let Some(to) = self.editor.as_ref().map(|ed| ed.state.read(cx).offset_at(at)) else { return };
        if let Some((_, was)) = &mut self.carried.held {
            *was = Some(to);
            cx.notify();
        }
    }

    /// Let go: the words where the pointer is, or, the press having gone
    /// nowhere, a caret there. Whether anything was held.
    fn put_down(&mut self, e: &gpui::MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.carried.edge.stop();
        let Some((_, to)) = self.carried.held.take() else { return false };
        cx.notify();
        match to {
            Some(to) => {
                let copy = e.modifiers.alt;
                let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) else { return true };
                let (text, sel) = {
                    let s = state.read(cx);
                    (s.value().to_string(), s.selected_range())
                };
                if let Some(edit) = dropped(&text, sel, to.min(text.len()), copy) {
                    state.update(cx, |s, cx| put(s, edit, window, cx));
                }
            }
            None => {
                // With ⌥ what is selected there stays so.
                if let Some(state) = self.editor.as_ref().filter(|_| !e.modifiers.alt).map(|ed| ed.state.clone()) {
                    state.update(cx, |s, cx| {
                        let at = s.offset_at(e.position);
                        s.set_selected_range(at..at, cx);
                    });
                }
            }
        }
        true
    }

    /// Where what is held would go.
    fn carried_caret(&self, cx: &gpui::App) -> Option<AnyElement> {
        use gpui_component::ActiveTheme as _;
        let to = self.carried.held.and_then(|(_, to)| to)?;
        let b = self.editor.as_ref()?.state.read(cx).range_to_bounds(&(to..to))?;
        let ink = cx.theme().caret;
        let bar = gpui::Bounds::new(b.origin, gpui::size(px(1.5), b.size.height));
        Some(gpui::canvas(|_, _, _| (), move |_, _, window, _| window.paint_quad(gpui::fill(bar, ink))).absolute().size_0().into_any_element())
    }

    /// A step of the code editor's history taken back, or made again.
    pub(crate) fn raw_history(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.editor.as_ref().filter(|ed| ed.saved.is_some()).map(|ed| ed.state.clone()) else { return };
        state.update(cx, |s, cx| {
            let stood = Stood::of(s);
            if redo { s.redo_step(window, cx) } else { s.undo_step(window, cx) }
            if let Some(stood) = stood {
                stood.hold(s, cx);
            }
        });
    }

    /// The editor's text and what is selected in it, the main one first.
    fn sublime_sels(&self, cx: &gpui::App) -> Option<(String, Vec<(Range<usize>, bool)>)> {
        let state = self.editor.as_ref()?.state.read(cx);
        Some((state.value().to_string(), state.selections()))
    }

    /// A change worked out from the text and the selection, made as one
    /// step of undo, in an editor that can be written in.
    fn sublime_edit(&mut self, make: impl Fn(&str, Range<usize>) -> Option<Edit>, window: &mut Window, cx: &mut Context<Self>) {
        self.sublime_make(false, &make, window, cx);
    }

    /// The same of a command of whole lines.
    fn sublime_lines(&mut self, make: impl Fn(&str, Range<usize>) -> Option<Edit>, window: &mut Window, cx: &mut Context<Self>) {
        self.sublime_make(true, &make, window, cx);
    }

    fn sublime_make(&mut self, lines: bool, make: &dyn Fn(&str, Range<usize>) -> Option<Edit>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((text, carets)) = self.sublime_sels(cx) else { return };
        let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()).filter(|s| s.read(cx).is_editable()) else { return };
        if let [(sel, _)] = &carets[..] {
            let Some(edit) = edit_with_ends(&text, sel.clone(), make) else { return };
            state.update(cx, |s, cx| put(s, edit, window, cx));
            return;
        }
        if !text.contains('\r') {
            let edits = at_each_caret(&text, &carets, lines, make);
            state.update(cx, |s, cx| s.edit_carets(edits, window, cx));
            return;
        }
        // Worked out on plain breaks, with those each line has put back.
        let plain = file_core::coding::plain_ends(&text);
        let carets: Vec<(Range<usize>, bool)> = carets.into_iter().map(|(sel, back)| (plain_range(&text, &sel), back)).collect();
        let edits = at_each_caret(&plain, &carets, lines, make);
        let made = together(carets.iter().map(|(sel, _)| sel.clone()).zip(edits).collect());
        let mut now = plain.into_owned();
        for (range, with) in made.edits.iter().rev() {
            now.replace_range(range.clone(), with);
        }
        let now = file_core::coding::keep_ends(&text, &now);
        let after = made.carets.iter().zip(&carets).map(|(sel, (_, back))| (own_range(&now, sel), *back)).collect();
        let Some((range, with)) = crate::pane::difference(&text, &now) else { return };
        state.update(cx, |s, cx| s.change_to(range, &with, after, window, cx));
    }

    /// A new selection worked out from the text and the selection, at each caret.
    fn sublime_select(&mut self, make: impl Fn(&str, Range<usize>) -> Option<Range<usize>>, cx: &mut Context<Self>) {
        let Some((text, carets)) = self.sublime_sels(cx) else { return };
        let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) else { return };
        let plain = file_core::coding::plain_ends(&text);
        let mut any = false;
        let now = carets
            .into_iter()
            .map(|(sel, back)| match make(&plain, plain_range(&text, &sel)) {
                Some(range) => {
                    any = true;
                    (own_range(&text, &range), false)
                }
                None => (sel, back),
            })
            .collect();
        if any {
            state.update(cx, |s, cx| s.set_selections(now, cx));
        }
    }

    /// Carets put by the words selected, which ⌘G then goes on with.
    fn sublime_carets(&mut self, does: impl FnOnce(&mut State, &mut Context<State>), cx: &mut Context<Self>) {
        self.sublime_slurp(cx);
        if let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) {
            state.update(cx, does);
        }
    }

    fn sublime_beside(&mut self, down: bool, cx: &mut Context<Self>) {
        if let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) {
            state.update(cx, |s, cx| s.add_caret_beside(down, cx));
        }
    }

    /// ⌘G and ⇧⌘G go by the find's words; ⌥⌘G and ⇧⌥⌘G (`under`) first
    /// make the words what is selected, or the caret's word.
    fn sublime_find(&mut self, forward: bool, under: bool, cx: &mut Context<Self>) {
        if under {
            self.sublime_slurp(cx);
        }
        if let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) {
            state.update(cx, |s, cx| {
                s.find_from_selection(forward, cx);
            });
        }
    }

    /// ⌘E: what is selected, or the caret's word, is what the find looks
    /// for, in the card when it opens.
    fn sublime_slurp(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) else { return };
        state.update(cx, |s, cx| {
            let text = s.value().to_string();
            let range = selection_or_word(&text, &s.selected_range());
            if !range.is_empty() {
                let case_insensitive = s.search_session().case_insensitive;
                s.set_search_query(text[range].to_string(), case_insensitive, cx);
            }
        });
    }

    /// The caret to the next part of a word, or the selection's moving
    /// end there.
    fn sublime_move(&mut self, forward: bool, extend: bool, cx: &mut Context<Self>) {
        self.sublime_go(|text, head| if forward { subword_end(text, head) } else { subword_start(text, head) }, extend, cx);
    }

    fn sublime_paragraph(&mut self, down: bool, extend: bool, cx: &mut Context<Self>) {
        self.sublime_go(|text, head| own_range(text, &{
            let plain = file_core::coding::plain_ends(text);
            let at = paragraph_edge(&plain, plain_range(text, &(head..head)).start, down);
            at..at
        }).start, extend, cx);
    }

    fn sublime_go(&mut self, to: impl Fn(&str, usize) -> usize, extend: bool, cx: &mut Context<Self>) {
        let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) else { return };
        state.update(cx, |s, cx| {
            let text = s.value().to_string();
            if s.caret_count() > 1 {
                let went = |(sel, back): (Range<usize>, bool)| {
                    let (anchor, head) = if back { (sel.end, sel.start) } else { (sel.start, sel.end) };
                    let to = to(&text, head);
                    if extend { (anchor.min(to)..anchor.max(to), to < anchor) } else { (to..to, false) }
                };
                let now = s.selections().into_iter().map(went).collect();
                return s.set_selections(now, cx);
            }
            let to = to(&text, s.cursor());
            if extend {
                s.extend_selection_to(to, cx);
            } else {
                s.set_selected_range(to..to, cx);
            }
        });
    }

    /// ⌃L: the caret's line to the middle of the view; with `by`, the
    /// view a line up (1) or down (-1), the caret where it is.
    fn sublime_scroll(&mut self, by: Option<f32>, cx: &mut Context<Self>) {
        let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) else { return };
        state.update(cx, |s, cx| {
            let at = s.scroll_offset();
            let Some(line) = s.line_height() else { return };
            let y = match by {
                Some(by) => (at.y + line * by).min(px(0.)),
                None => {
                    let row = s.cursor_position().line as usize;
                    let Some((top, view)) = s.line_top(row) else { return };
                    (view / 2. - line / 2. - top).min(px(0.))
                }
            };
            s.set_scroll_offset(point(at.x, y), cx);
        });
    }

    /// ⌥⌘[ and ⌥⌘]: the section the caret is in folded or opened; ⌘K ⌘0
    /// every section open.
    fn sublime_fold(&mut self, fold: Option<bool>, cx: &mut Context<Self>) {
        let Some(state) = self.editor.as_ref().map(|ed| ed.state.clone()) else { return };
        state.update(cx, |s, cx| match fold {
            Some(fold) => {
                s.fold_at_caret(fold, cx);
            }
            None => s.unfold_all(cx),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A text as it is after a command, the selection between bars.
    fn done(text: &str, sel: Range<usize>, make: impl FnOnce(&str, Range<usize>) -> Option<Edit>) -> String {
        let edit = edit_with_ends(text, sel, make).unwrap();
        let mut now = format!("{}{}{}", &text[..edit.range.start], edit.with, &text[edit.range.end..]);
        now.insert(edit.select.end, '|');
        now.insert(edit.select.start, '|');
        now
    }

    /// A text after a command at several carets (`|`), the carets in it.
    fn done_at(text: &str, lines: bool, make: impl Fn(&str, Range<usize>) -> Option<Edit>) -> String {
        let (mut plain, mut carets) = (String::new(), Vec::new());
        for c in text.chars() {
            if c == '|' { carets.push((plain.len()..plain.len(), false)) } else { plain.push(c) }
        }
        let edits = at_each_caret(&plain, &carets, lines, &make);
        let made = together(carets.iter().map(|(sel, _)| sel.clone()).zip(edits).collect());
        for (range, with) in made.edits.iter().rev() {
            plain.replace_range(range.clone(), with);
        }
        let mut at: Vec<usize> = made.carets.iter().map(|r| r.end).collect();
        at.sort();
        at.dedup();
        for at in at.into_iter().rev() {
            plain.insert(at, '|');
        }
        plain
    }

    #[test]
    fn a_command_is_done_at_every_caret() {
        // Lines beside each other go as one, past the one over them.
        assert_eq!(done_at("a\nb|\nc|c\nd\ne|", true, |t, s| swap_lines(t, s, true)), "b|\nc|c\na\ne|\nd");
        assert_eq!(done_at("a|\nb\nc|\nd", true, |t, s| swap_lines(t, s, false)), "b\na|\nd\nc|");
        assert_eq!(done_at("a|\nb|b\nc\nd|", true, delete_line), "c|");
        assert_eq!(done_at("a|\nb\nc|\nd", true, join_lines), "a| b\nc| d");
        // Two carets on a line comment it once, each by its letters.
        assert_eq!(done_at("a|b|\n  c|", false, |t, s| comment(t, s, "#", false)), "# a|b|\n  # c|");
        assert_eq!(done_at("# a|b\n  # c|", false, |t, s| comment(t, s, "#", true)), "a|b\n  c|");
        assert_eq!(done_at("one| two|", false, |t, s| change_case(t, s, true)), "ONE| TWO|");
        assert_eq!(done_at("a|\nb|", false, |t, s| Some(duplicate(t, s))), "a\na|\nb\nb|");
        assert_eq!(done_at("  a|\nb|", false, |t, s| Some(insert_line(t, s, true))), "  a\n  |\nb\n|");
    }

    #[test]
    fn every_line_has_the_mark_or_none_is_told_it_has() {
        assert_eq!(commented("# a\n\n# b", &(0..8), "#"), Some(true));
        assert_eq!(commented("# a\nb", &(0..5), "#"), Some(false));
        assert_eq!(commented("  \n", &(0..1), "#"), None);
    }

    /// The line commands in a file with breaks of both kinds: each line
    /// keeps its own, and a new one has its neighbor's.
    #[test]
    fn line_commands_keep_each_lines_break() {
        let text = "one\r\n  two\nthree\r\n";
        assert_eq!(done(text, 3..3, |t, s| Some(insert_line(t, s, true))), "one\r\n||\r\n  two\nthree\r\n");
        assert_eq!(done(text, 8..8, |t, s| Some(insert_line(t, s, false))), "one\r\n  ||\r\n  two\nthree\r\n");
        assert_eq!(done(text, 0..0, join_lines), "one|| two\r\nthree\r\n");
        assert_eq!(done(text, 1..1, |t, s| Some(duplicate(t, s))), "one\r\no||ne\r\n  two\nthree\r\n");
        assert_eq!(done(text, 1..1, delete_line), " || two\nthree\r\n");
        assert_eq!(done(text, 3..3, |t, s| transpose(t, s.start)), "oen||\r\n  two\nthree\r\n");
        assert_eq!(done("b\r\na\r\nc\n", 0..0, |t, s| sort_lines(t, s, false)), "||a\r\nb\r\nc\n");
        assert_eq!(done(text, 0..0, |t, s| toggle_comment(t, s, "#")), "# ||one\r\n  two\nthree\r\n");
    }

    /// The text and selection after ⇧⌘C.
    fn coded(text: &str, sel: Range<usize>) -> (String, Range<usize>) {
        let e = toggle_code(text, sel).expect("an edit");
        let mut out = text.to_string();
        out.replace_range(e.range, &e.with);
        (out, e.select)
    }

    #[test]
    fn words_become_code_and_code_words_again() {
        // What is selected, its spaces left out.
        assert_eq!(coded("a word here", 2..6), ("a `word` here".into(), 3..7));
        assert_eq!(coded("a word here", 1..7), ("a `word` here".into(), 3..7));
        // The code the caret is in, or the selection, made words.
        assert_eq!(coded("a `word` here", 5..5), ("a word here".into(), 4..4));
        assert_eq!(coded("a `word` here", 3..7), ("a word here".into(), 2..6));
        assert_eq!(coded("a `word` here", 2..8), ("a word here".into(), 2..6));
        assert_eq!(coded("x ``a`b`` y", 5..5), ("x a`b y".into(), 3..3));
        // The caret's word.
        assert_eq!(coded("say hi", 5..5), ("say `hi`".into(), 6..6));
        // Nothing there: a pair to type into, and in one, none.
        assert_eq!(coded("a  b", 2..2), ("a `` b".into(), 3..3));
        assert_eq!(coded("a `` b", 3..3), ("a  b".into(), 2..2));
        // A code block is not a code span.
        assert_eq!(coded("```\nlet x\n```", 8..8).0, "```\nlet `x`\n```");
    }

    fn apply(text: &str, e: &Edit) -> String {
        format!("{}{}{}", &text[..e.range.start], e.with, &text[e.range.end..])
    }

    #[test]
    fn lines_go_and_come_as_sublime_text_has_them() {
        let t = "one\ntwo\nthree";
        let e = delete_line(t, 5..5).unwrap();
        assert_eq!(apply(t, &e), "one\nthree");
        assert_eq!(e.select, 5..5, "the caret keeps its place across");
        let e = delete_line(t, 10..10).unwrap();
        assert_eq!(apply(t, &e), "one\ntwo", "the last line takes the break before it");
        let e = insert_line("  a\nb", 1..1, true);
        assert_eq!(apply("  a\nb", &e), "  a\n  \nb");
        assert_eq!(e.select, 6..6);
        let e = insert_line("  a\nb", 2..2, false);
        assert_eq!(apply("  a\nb", &e), "  \n  a\nb");
        let e = swap_lines(t, 5..5, true).unwrap();
        assert_eq!(apply(t, &e), "two\none\nthree");
        assert_eq!(e.select, 1..1);
        let e = swap_lines(t, 5..5, false).unwrap();
        assert_eq!(apply(t, &e), "one\nthree\ntwo");
        assert_eq!(&apply(t, &e)[e.select.start..e.select.start + 1], "w");
        assert!(swap_lines(t, 0..0, true).is_none() && swap_lines(t, 9..9, false).is_none());
        let e = duplicate(t, 5..5);
        assert_eq!(apply(t, &e), "one\ntwo\ntwo\nthree");
        assert_eq!(e.select, 9..9, "onto the copy");
        let e = join_lines("a  \n   b\nc", 0..0).unwrap();
        assert_eq!(apply("a  \n   b\nc", &e), "a b\nc");
        let e = sort_lines("b\nA\nc", 0..0, false).unwrap();
        assert_eq!(apply("b\nA\nc", &e), "A\nb\nc");
    }

    #[test]
    fn a_comment_goes_on_and_comes_off() {
        let t = "fn a() {\n    x();\n    y();\n}";
        let e = toggle_comment(t, 13..20, "//").unwrap();
        let on = apply(t, &e);
        assert_eq!(on, "fn a() {\n    // x();\n    // y();\n}");
        let e = toggle_comment(&on, 13..25, "//").unwrap();
        assert_eq!(apply(&on, &e), t);
        let e = block_comment("<p>hi</p>", 0..9, ("<!--", "-->"));
        let on = apply("<p>hi</p>", &e);
        assert_eq!(on, "<!-- <p>hi</p> -->");
        let e = block_comment(&on, 0..on.len(), ("<!--", "-->"));
        assert_eq!(apply(&on, &e), "<p>hi</p>");
    }

    #[test]
    fn a_comment_on_odd_lines_is_no_crash() {
        // A line of spaces alone, with the caret on it.
        let t = "- a\n    \n- b";
        let e = block_comment(t, 6..6, ("<!--", "-->"));
        assert_eq!(apply(t, &e), "- a\n    <!--  -->\n- b");
        let e = block_comment("  \r\n", 0..0, ("<!--", "-->"));
        assert_eq!(e.range, 2..2);
        // A mark after a no-break space or an ideographic one is not
        // where the indent ends: the line is commented, not cut inside.
        for t in ["\u{a0}# x", "\u{3000}# x"] {
            let e = toggle_comment(t, 0..0, "#").unwrap();
            assert_eq!(apply(t, &e), format!("# {t}"));
        }
    }

    #[test]
    fn words_brackets_and_lines() {
        assert_eq!(subword_end("fooBarBaz", 0), 3);
        assert_eq!(subword_end("fooBarBaz", 3), 6);
        assert_eq!(subword_end("HTTPServer", 0), 4);
        assert_eq!(subword_end("snake_case", 5), 10);
        assert_eq!(subword_start("fooBarBaz", 9), 6);
        assert_eq!(subword_start("snake_case", 6), 0);
        assert_eq!(jump_to_bracket("f(a, [b])", 1), Some(8));
        assert_eq!(jump_to_bracket("f(a, [b])", 9), Some(1));
        assert_eq!(jump_to_bracket("f(a, b)", 3), Some(6));
        assert_eq!(expand_to_brackets("f(a [b] c)", 5..5), Some(5..6));
        assert_eq!(expand_to_brackets("f(a [b] c)", 5..6), Some(4..7));
        assert_eq!(expand_to_brackets("f(a [b] c)", 4..7), Some(2..9));
        let drop = |sel, to, copy| dropped("one two three", sel, to, copy).map(|e| (apply("one two three", &e), e.select));
        assert_eq!(drop(4..8, 0, false), Some(("two one three".into(), 0..4)));
        assert_eq!(drop(0..4, 8, false), Some(("two one three".into(), 4..8)));
        assert_eq!(drop(0..4, 8, true), Some(("one two one three".into(), 8..12)));
        assert!(drop(0..4, 3, false).is_none());
        let t = "ab cd\n\n  ef\ngh";
        assert_eq!([paragraph_edge(t, 1, true), paragraph_edge(t, 5, true), paragraph_edge(t, 14, true)], [5, 11, 14]);
        assert_eq!([paragraph_edge(t, 14, false), paragraph_edge(t, 12, false), paragraph_edge(t, 7, false), paragraph_edge(t, 0, false)], [12, 7, 0, 0]);
        let e = transpose("ab", 1).unwrap();
        assert_eq!(apply("ab", &e), "ba");
        assert_eq!(apply("ab", &transpose("ab", 2).unwrap()), "ba");
        assert_eq!(expand_to_line("a\nb\nc", 0..0, false), 0..2);
        assert_eq!(expand_to_line("a\nb\nc", 0..2, false), 0..4);
        assert_eq!(change_case("say hi", 5..5, true).map(|e| apply("say hi", &e)), Some("say HI".into()));
        assert_eq!(word_at("one two", 5), 4..7);
        assert_eq!(word_at("比较严重的问题", 6), 6..12);
        assert_eq!(subword_end("比较严重的问题", 6), 12);
        assert_eq!(subword_start("比较严重的问题", 12), 6);
    }
}
