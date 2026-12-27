use std::{
    cell::{Cell, RefCell},
    ops::{Range, RangeInclusive},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use gpui::{HighlightStyle, SharedString, Task};
use gpui_base::input::{
    EditorState, FoldRange, HighlightStyleResolver, InputEdit as BaseInputEdit, InputHighlighter,
    InputHighlighterFactory, RopeExt as _,
};
use ropey::{LineType, Rope};
use tree_sitter::{InputEdit, ParseOptions, Point};

use super::{
    LanguageRegistry, SyntaxHighlighter,
    highlighter::{INJECTION_PARSE_TIMEOUT, collect_changed_ranges, parse_input_bytes},
};

pub(crate) fn input_highlighter_factory() -> InputHighlighterFactory {
    Rc::new(|language| {
        // Studio: separated text has a highlighter of its own, with no
        // grammar behind it.
        if language == "csv" || language == "tsv" {
            return Some(Box::new(super::delimited::DelimitedInputHighlighter::new(language))
                as Box<dyn InputHighlighter>);
        }
        LanguageRegistry::singleton().has_parser(language).then(|| {
            Box::new(TreeSitterInputHighlighter::new(language)) as Box<dyn InputHighlighter>
        })
    })
}

/// Budget of the synchronous parse while editing: an incremental reparse
/// of valid code costs microseconds, and the cap keeps a pathological parse
/// (error recovery on broken code) from stalling typing for long.
const SYNC_PARSE_TIMEOUT: Duration = Duration::from_millis(2);
/// Budget of a buffer's first synchronous parse, paid once during the
/// first layout rather than per keystroke, so it can be larger: a file
/// parsed within it is highlighted in the first drawn frame, with no
/// flash of unhighlighted text.
/// Studio: 60, where upstream gives it 16: a file opened was drawn in one
/// color for a moment first.
const FIRST_PARSE_TIMEOUT: Duration = Duration::from_millis(60);
const SYNC_PARSE_MAX_BYTES: usize = 256 * 1024;
const PARSE_DEBOUNCE: Duration = Duration::from_millis(150);

struct TreeSitterInputHighlighter {
    inner: Rc<RefCell<SyntaxHighlighter>>,
    parse_task: Rc<RefCell<Option<Task<()>>>>,
    /// Whether a parse of this buffer has ever completed, synchronously or
    /// from the background.  The tree's presence cannot tell this: a first
    /// parse that misses the budget is restored as the empty placeholder
    /// tree, so keying "first parse" off `tree()` would miss it.
    parsed: Rc<Cell<bool>>,
}

impl TreeSitterInputHighlighter {
    fn new(language: &str) -> Self {
        Self {
            inner: Rc::new(RefCell::new(SyntaxHighlighter::new(language))),
            parse_task: Rc::new(RefCell::new(None)),
            parsed: Rc::new(Cell::new(false)),
        }
    }

    /// The synchronous parse budget: the larger first-parse budget while no
    /// parse of the buffer has ever landed (including a retry before the
    /// background parse of a first parse that missed the budget lands, since
    /// that parse is cold too), the small edit budget once one has.
    fn parse_timeout(&self) -> Option<Duration> {
        let first_parse = !self.parsed.get();
        Some(if first_parse {
            FIRST_PARSE_TIMEOUT
        } else {
            SYNC_PARSE_TIMEOUT
        })
    }

    /// Settle after the edits reached the tree: drop a pending background
    /// parse when the synchronous one `completed`, or schedule one for `text`.
    fn finish_update(
        &mut self,
        completed: bool,
        text: &Rope,
        folding: bool,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<EditorState>,
    ) {
        if completed {
            self.parse_task.borrow_mut().take();
            self.parsed.set(true);
            return;
        }

        let highlighter = self.inner.clone();
        let parse_task = self.parse_task.clone();
        let parsed = self.parsed.clone();
        // The debounce exists to coalesce edits; a buffer's first parse has
        // nothing to coalesce, and paying it there delays the first colours
        // by the full debounce for no benefit.
        let first_parse = !parsed.get();
        let text = text.clone();
        let text_for_apply = text.clone();
        let cancel = Arc::new(AtomicBool::new(false));

        let task = cx.spawn_in(window, async move |entity, cx| {
            struct CancelOnDrop(Arc<AtomicBool>);
            impl Drop for CancelOnDrop {
                fn drop(&mut self) {
                    self.0.store(true, Ordering::Relaxed);
                }
            }
            let _cancel_guard = CancelOnDrop(cancel.clone());
            if !first_parse {
                cx.background_executor().timer(PARSE_DEBOUNCE).await;
            }

            // Capture the host tree and injection snapshot only after the
            // debounce window settles, so rapid keystrokes cancelled before
            // debounce never clone (or drop on the main thread) all syntax trees.
            let (language, old_tree, injection_data) = {
                let inner = highlighter.borrow();
                if !inner.text().eq(&text) {
                    return;
                }
                (
                    inner.language().clone(),
                    inner.tree().cloned(),
                    inner.injection_parse_data(),
                )
            };

            let parse_cancel = cancel.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let (mut parser, grammar) =
                        LanguageRegistry::singleton().parser(&language).ok()?;
                    parser.set_language(&grammar).ok()?;
                    let mut progress = |_: &tree_sitter::ParseState| {
                        if parse_cancel.load(Ordering::Relaxed) {
                            std::ops::ControlFlow::Break(())
                        } else {
                            std::ops::ControlFlow::Continue(())
                        }
                    };
                    let options = ParseOptions::new().progress_callback(&mut progress);
                    let tree = parser.parse_with_options(
                        &mut |offset, _| parse_input_bytes(&text, offset),
                        old_tree.as_ref(),
                        Some(options),
                    )?;
                    if parse_cancel.load(Ordering::Relaxed) {
                        return None;
                    }
                    let host_changed_ranges = old_tree
                        .as_ref()
                        .map(|old| collect_changed_ranges(old, &tree))
                        .unwrap_or_default();
                    // `cancel` only reaches the host parse, so each injection layer
                    // keeps its fixed budget here, as before.
                    // The query is unbounded here: off the main thread it runs to
                    // completion.
                    let injections = injection_data
                        .and_then(|data| {
                            SyntaxHighlighter::compute_injection_layers_with_changed_ranges(
                                data,
                                &tree,
                                &text,
                                &host_changed_ranges,
                                Some(INJECTION_PARSE_TIMEOUT),
                                None,
                            )
                        })
                        .unwrap_or_default();
                    let folds = if folding {
                        extract_fold_ranges(&tree, &text)
                    } else {
                        Vec::new()
                    };
                    Some((tree, injections, folds))
                })
                .await;

            if let Some((tree, injections, folds)) = result {
                highlighter
                    .borrow_mut()
                    .apply_background_tree(tree, &text_for_apply, injections);
                parsed.set(true);
                let _ = entity.update(cx, |state, cx| {
                    state.apply_highlighter_fold_candidates(folds, cx);
                });
            }
        });
        parse_task.borrow_mut().replace(task);
    }
}

impl SyntaxHighlighter {
    pub(crate) fn update_input(
        &mut self,
        edit: Option<BaseInputEdit>,
        text: &Rope,
        timeout: Option<Duration>,
    ) -> bool {
        self.update(edit.map(to_tree_sitter_edit), text, timeout)
    }
}

impl InputHighlighter for TreeSitterInputHighlighter {
    fn language(&self) -> SharedString {
        self.inner.borrow().language().clone()
    }

    fn update(
        &mut self,
        edit: Option<BaseInputEdit>,
        text: &Rope,
        folding: bool,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<EditorState>,
    ) {
        let edit = edit.map(to_tree_sitter_edit);
        let timeout = self.parse_timeout();
        let completed = {
            let mut highlighter = self.inner.borrow_mut();
            if text.len() > SYNC_PARSE_MAX_BYTES {
                highlighter.edit_tree(edit, text);
                false
            } else {
                highlighter.update(edit, text, timeout)
            }
        };
        self.finish_update(completed, text, folding, window, cx);
    }

    fn update_batch(
        &mut self,
        edits: &[(BaseInputEdit, Rope)],
        folding: bool,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<EditorState>,
    ) {
        let Some((_, text)) = edits.last() else {
            return;
        };
        let edits: Vec<InputEdit> = edits
            .iter()
            .map(|(edit, _)| to_tree_sitter_edit(*edit))
            .collect();
        let timeout = self.parse_timeout();
        let completed = {
            let mut highlighter = self.inner.borrow_mut();
            if text.len() > SYNC_PARSE_MAX_BYTES {
                for edit in edits {
                    highlighter.edit_tree(Some(edit), text);
                }
                false
            } else {
                highlighter.update_edits(&edits, text, timeout)
            }
        };
        self.finish_update(completed, text, folding, window, cx);
    }

    fn styles(
        &self,
        range: &Range<usize>,
        resolver: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        self.inner.borrow().styles(range, resolver)
    }
    fn fold_ranges(&self, text: &Rope) -> Vec<FoldRange> {
        self.inner
            .borrow()
            .tree()
            .map(|tree| extract_fold_ranges(tree, text))
            .unwrap_or_default()
    }

    /// (Studio addition.)
    fn tree_now(&self) -> Option<Box<dyn std::any::Any>> {
        let tree = self.inner.borrow().fresh_tree().cloned()?;
        Some(Box::new(tree))
    }

    fn fold_ranges_for_edit(&self, range: Range<usize>, text: &Rope) -> Vec<FoldRange> {
        self.fold_ranges_for_edits(&[range], text)
    }

    /// Studio: one walk for the edits of every caret. Upstream walked the tree
    /// once for each, which at a thousand carets in a long file took seconds.
    fn fold_ranges_for_edits(&self, ranges: &[Range<usize>], text: &Rope) -> Vec<FoldRange> {
        // `adjust_folds_for_edit` drops every candidate whose lines touch the
        // edit, so the re-extraction covers those lines, not just its bytes.
        let row = |offset: usize| text.offset_to_point(offset.min(text.len())).row;
        let rows: Vec<_> = ranges.iter().map(|range| row(range.start)..=row(range.end)).collect();
        self.inner
            .borrow()
            .tree()
            .map(|tree| extract_fold_ranges_in_rows(tree, text, &rows))
            .unwrap_or_default()
    }
}

fn to_tree_sitter_edit(edit: BaseInputEdit) -> InputEdit {
    InputEdit {
        start_byte: edit.start_byte,
        old_end_byte: edit.old_end_byte,
        new_end_byte: edit.new_end_byte,
        start_position: Point::new(edit.start_position.row, edit.start_position.column),
        old_end_position: Point::new(edit.old_end_position.row, edit.old_end_position.column),
        new_end_position: Point::new(edit.new_end_position.row, edit.new_end_position.column),
    }
}

fn extract_fold_ranges(tree: &tree_sitter::Tree, text: &Rope) -> Vec<FoldRange> {
    extract_fold_ranges_in_rows(tree, text, &[0..=usize::MAX])
}

/// Fold ranges of the nodes whose rows intersect any of `rows`. A fold can end on the row
/// after its node (see [`fold_range_for_node`]), so that row counts as one of the node's.
///
/// Studio: what stands before the rows is gone past by the tree's own measure of its
/// parts. Upstream looked at every child of the root at each letter typed, 20 ms of
/// them in a file of 100,000 lines.
fn extract_fold_ranges_in_rows(
    tree: &tree_sitter::Tree,
    text: &Rope,
    rows: &[RangeInclusive<usize>],
) -> Vec<FoldRange> {
    fn collect(
        node: tree_sitter::Node,
        text: &Rope,
        rows: &RangeInclusive<usize>,
        ranges: &mut Vec<FoldRange>,
    ) {
        // A markdown list is not a fold of its own: it starts on the
        // line its first item does, one mark stands there, and that
        // mark is the item's, as every other item's is. With the list
        // kept, the first item's mark folded every item. (Studio
        // addition.)
        if node.kind() != "list"
            && let Some(range) = fold_range_for_node(node, text)
            && hides_words(text, range)
        {
            ranges.push(range);
        }
        children(node, text, rows, ranges);
    }

    fn children(
        node: tree_sitter::Node,
        text: &Rope,
        rows: &RangeInclusive<usize>,
        ranges: &mut Vec<FoldRange>,
    ) {
        let mut cursor = node.walk();
        // The first that ends on the row before them or further on.
        let from = match rows.start().checked_sub(2) {
            Some(row) => Point::new(row, u32::MAX as usize),
            None => Point::new(0, 0),
        };
        if cursor.goto_first_child_for_point(from).is_none() {
            return;
        }
        loop {
            let child = cursor.node();
            let (start, end) = (child.start_position().row, child.end_position().row);
            if start > *rows.end() {
                return;
            }
            // A node on one row has no child that spans two rows.
            if child.is_named() && end != start && end + 1 >= *rows.start() {
                collect(child, text, rows, ranges);
            }
            if !cursor.goto_next_sibling() {
                return;
            }
        }
    }

    let mut ranges = Vec::new();
    for rows in rows {
        children(tree.root_node(), text, rows, &mut ranges);
    }
    ranges.sort_by_key(|range| range.start_line);
    ranges.dedup_by_key(|range| range.start_line);
    ranges
}

/// Whether a fold hides anything to read: the rows it hides are the ones
/// between its first and last, and a node that ends at the start of a line
/// (an HTML block, a paragraph) takes the blank line after it along. One such
/// fold hid a blank line and nothing else. (Studio addition.)
fn hides_words(text: &Rope, range: FoldRange) -> bool {
    (range.start_line + 1..range.end_line.min(text.lines_len())).any(|row| text.slice_line(row).chars().any(|c| !c.is_whitespace()))
}

/// The fold of a multi-row node. The node's last row goes with the fold (hidden), unless it
/// closes a bracket that the first row opens (`FROM (` … `) t;`: the closer stays visible, as
/// VS Code and Zed do) or more code follows the node on that row (`) t; SELECT 1`).
///
/// A node that ends at column 0, such as a Markdown section ending where the next heading
/// starts, has no text on its end row, so its last row is the one before and that end row
/// stays visible.
fn fold_range_for_node(node: tree_sitter::Node, text: &Rope) -> Option<FoldRange> {
    let start = node.start_position().row;
    let end = node.end_position().row;
    if node.end_position().column == 0 {
        return (end - start >= 2).then(|| FoldRange::new(start, end));
    }
    let start_line = text.get_line(start, LineType::LF)?.to_string();
    let end_line = text.get_line(end, LineType::LF)?.to_string();
    let line_start = text.line_to_byte_idx(end, LineType::LF);
    let rest = end_line.get(node.end_byte().checked_sub(line_start)?..)?;
    if closes_opened_bracket(&start_line, &end_line) || has_code_after(rest) {
        (end - start >= 2).then(|| FoldRange::new(start, end))
    } else {
        Some(FoldRange::new(start, end + 1))
    }
}

/// The first row ends with an opening bracket and the last row starts with its closer.
fn closes_opened_bracket(first_row: &str, last_row: &str) -> bool {
    let Some(open) = first_row.trim_end().chars().last() else {
        return false;
    };
    let close = match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        _ => return false,
    };
    last_row.trim_start().starts_with(close)
}

/// Text after a node on its last row is code, not just separators or a trailing comment.
fn has_code_after(rest: &str) -> bool {
    let rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ';' || c == ',');
    !(rest.is_empty() || rest.starts_with("--") || rest.starts_with("//") || rest.starts_with('#'))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fold ranges of `source` parsed as `language`, as `(start_line, end_line)`.
    fn fold_spans(language: &str, source: &str) -> Vec<(usize, usize)> {
        let text = Rope::from(source);
        let mut highlighter = SyntaxHighlighter::new(language);
        highlighter.update(None, &text, None);
        let tree = highlighter
            .tree()
            .expect("the highlighter parsed the source");
        extract_fold_ranges(tree, &text)
            .iter()
            .map(|range| (range.start_line, range.end_line))
            .collect()
    }

    /// Studio: the folds asked for by their rows are those a look at every node
    /// finds there.
    #[test]
    fn folds_are_found_by_their_rows() {
        fn walk(node: tree_sitter::Node, text: &Rope, rows: &[RangeInclusive<usize>], ranges: &mut Vec<FoldRange>) {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                let (start, end) = (child.start_position().row, child.end_position().row);
                if end == start || !rows.iter().any(|rows| end + 1 >= *rows.start() && start <= *rows.end()) {
                    continue;
                }
                ranges.extend(fold_range_for_node(child, text).filter(|range| hides_words(text, *range)));
                walk(child, text, rows, ranges);
            }
        }
        let source = "fn a() {\n    if x {\n        y();\n    }\n}\n\nstruct B {\n    c: u8,\n}\n\nfn d() {\n    e(\n        1,\n    );\n}\n".repeat(20);
        let text = Rope::from(source.as_str());
        let mut highlighter = SyntaxHighlighter::new("rust");
        highlighter.update(None, &text, None);
        let tree = highlighter.tree().unwrap();
        let last = text.lines_len();
        for row in 0..last {
            for rows in [vec![row..=row], vec![row..=row + 3, row + 9..=row + 9, last..=last]] {
                let mut every = Vec::new();
                walk(tree.root_node(), &text, &rows, &mut every);
                every.sort_by_key(|range| range.start_line);
                every.dedup_by_key(|range| range.start_line);
                let found = extract_fold_ranges_in_rows(tree, &text, &rows);
                let lines = |ranges: &[FoldRange]| ranges.iter().map(|r| (r.start_line, r.end_line)).collect::<Vec<_>>();
                assert_eq!(lines(&found), lines(&every), "{rows:?}");
            }
        }
    }

    #[test]
    fn statement_without_brackets_hides_its_last_line() {
        // `WHERE id = 1;` is the last row of the statement and of the WHERE clause,
        // so both folds hide it.
        assert_eq!(
            fold_spans("sql", "SELECT id\nFROM users\nWHERE id = 1;\n"),
            [(0, 3), (1, 3)]
        );
    }

    #[test]
    fn statement_ending_on_the_last_text_line_still_folds() {
        assert_eq!(
            fold_spans("sql", "SELECT 1\nFROM t\nWHERE a = 1"),
            [(0, 3), (1, 3)]
        );
    }

    #[test]
    fn closing_bracket_line_stays_visible() {
        assert_eq!(
            fold_spans("json", "{\n  \"a\": 1,\n  \"b\": 2\n}"),
            [(0, 3)]
        );
        assert_eq!(
            fold_spans("rust", "fn main() {\n    let x = 1;\n}\n"),
            [(0, 2)]
        );
    }

    #[test]
    fn code_after_the_node_on_its_last_line_stays_visible() {
        // The statement ends with `;` on row 2, and `SELECT 3` follows it there.
        assert_eq!(
            fold_spans("sql", "SELECT 1\nFROM t\nWHERE a = 1; SELECT 3\n"),
            [(0, 2)]
        );
    }

    #[test]
    fn separators_and_comments_after_the_node_do_not_count_as_code() {
        assert_eq!(
            fold_spans("sql", "SELECT id\nFROM users\nWHERE id = 1; -- done\n"),
            [(0, 3), (1, 3)]
        );
    }

    #[test]
    fn two_line_node_folds_its_last_line() {
        assert_eq!(fold_spans("sql", "SELECT id\nFROM users;\n"), [(0, 2)]);
    }

    #[test]
    fn one_line_node_is_not_a_fold() {
        assert!(fold_spans("sql", "SELECT 1;\n").is_empty());
    }

    #[cfg(feature = "tree-sitter-markdown")]
    #[test]
    fn section_fold_keeps_the_next_heading_visible() {
        // The `## Test` section ends at column 0 of `## Next Week` (row 4).
        assert_eq!(
            fold_spans(
                "markdown",
                "## Test\n\n### Level 3\n\n## Next Week\n\n### Thursday\n"
            ),
            // Studio: the fold at row 2 would hide a blank row alone.
            [(0, 4), (4, 7)]
        );
    }

    // The first-parse timings, through the real editor: a harness rendering
    // the component `Editor` (which installs this adapter) on a test window,
    // with fold candidates as the observable — they are read from the syntax
    // tree, so they exist exactly when a parse has landed, synchronously or
    // from the background.
    #[cfg(feature = "tree-sitter-c")]
    mod first_parse {
        use gpui::{
            AppContext as _, Entity, IntoElement, ParentElement, Render, Styled, TestAppContext,
            VisualTestContext, Window, div,
        };

        use crate::input::{Editor, EditorState};

        struct Harness {
            state: Entity<EditorState>,
        }

        impl Render for Harness {
            fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
                div().size_full().child(Editor::new(&self.state))
            }
        }

        /// An editor for `text` with the C grammar and folding on, in a test
        /// window that renders it.
        fn editor<'a>(
            cx: &'a mut TestAppContext,
            text: String,
        ) -> (Entity<EditorState>, &'a mut VisualTestContext) {
            cx.update(crate::init);
            let (harness, cx) = cx.add_window_view(move |window, cx| {
                let state = cx.new(|cx| {
                    EditorState::new(window, cx)
                        .language("c")
                        .folding(true)
                        .default_value(text)
                });
                Harness { state }
            });
            let state = cx.update(|_, cx| harness.read(cx).state.clone());
            (state, cx)
        }

        /// `count` three-line C functions, each one foldable node.  1,100 of
        /// them (~42 KB) parse in ~5 ms, inside the first-parse budget but
        /// past the 2 ms edit budget; 6,300 (~240 KB, under the 256 KB
        /// sync-parse size cap) parse for well past the first-parse budget
        /// even on a fast machine.
        fn functions(count: usize) -> String {
            (0..count)
                .map(|i| format!("int f_{i}(int x) {{\n    return x + {i};\n}}\n"))
                .collect()
        }

        #[gpui::test]
        fn initial_folds_apply_to_small_and_background_parsed_files(cx: &mut TestAppContext) {
            // The larger file exceeds the synchronous parse size cap.
            for count in [3, 10_000] {
                let (editor, cx) = editor(cx, String::new());
                cx.update(|window, cx| {
                    editor.update(cx, |state, cx| {
                        state.set_value(functions(count), window, cx);
                        state.set_initial_folded_lines([3], cx);
                    });
                    window.draw(cx).clear(cx);
                });
                cx.cx.run_until_parked();
                cx.update(|_, cx| {
                    let map = editor.read(cx).display_map();
                    assert!(map.is_folded_at(3));
                    assert!(!map.is_folded_at(0));
                });
            }
        }

        /// A file within the first-parse budget is parsed in the first drawn
        /// frame: its folds are known without any background work, so the
        /// first frame is highlighted and shows no flash of plain text.
        #[gpui::test]
        fn a_file_within_the_first_parse_budget_parses_in_the_first_frame(cx: &mut TestAppContext) {
            let (editor, cx) = editor(cx, functions(1100));
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let folds = cx.update(|_, cx| editor.read(cx).fold_candidates().to_vec());
            assert!(
                !folds.is_empty(),
                "the sync parse completed in the first frame"
            );
        }

        /// A file past the budget starts its background parse immediately:
        /// the tree (and the folds) land as soon as the background executor
        /// runs, without waiting out the 150 ms edit debounce.  The clock is
        /// never advanced, so a parse parked on the debounce timer cannot
        /// land and the test fails.
        #[gpui::test]
        fn a_first_background_parse_does_not_wait_for_the_edit_debounce(cx: &mut TestAppContext) {
            let (editor, cx) = editor(cx, functions(6300));
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.cx.run_until_parked();

            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.cx.run_until_parked();
            let folds = cx.update(|_, cx| editor.read(cx).fold_candidates().to_vec());
            assert!(
                !folds.is_empty(),
                "the background parse landed without the debounce"
            );
        }
    }

    #[cfg(feature = "tree-sitter-rust")]
    #[gpui::test]
    fn large_file_rapid_edits_coalesce_and_match_fresh_parse_after_debounce(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::{AppContext as _, IntoElement, ParentElement, Render, Styled, Window, div};
        use gpui_base::input::Point as BasePoint;

        use crate::highlighter::HighlightTheme;
        use crate::input::Editor;

        struct Harness {
            state: gpui::Entity<EditorState>,
        }
        impl Render for Harness {
            fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
                div().size_full().child(Editor::new(&self.state))
            }
        }

        cx.update(crate::init);
        let (harness, cx) = cx.add_window_view(|window, cx| {
            let state = cx.new(|cx| EditorState::new(window, cx));
            Harness { state }
        });
        let state = cx.update(|_, cx| harness.read(cx).state.clone());

        // > 256 KB Rust file with 600+ macros so edits go through `edit_tree` +
        // debounced `finish_update`.
        let mut source = String::from("fn head() { println!(\"before\"); }\n");
        for i in 0..5000 {
            source.push_str(&format!(
                "fn f_{i}(v: usize) {{ println!(\"item {{}} -> {{}}\", {i}, v + {i}); }}\n"
            ));
        }
        assert!(source.len() > SYNC_PARSE_MAX_BYTES);

        let mut adapter = TreeSitterInputHighlighter::new("rust");
        let initial_rope = Rope::from_str(&source);
        cx.update(|window, cx| {
            state.update(cx, |_, cx| {
                adapter.update(None, &initial_rope, false, window, cx);
            });
        });
        cx.cx.run_until_parked();

        // Rapid edits inside the first macro before the debounce window fires.
        for (target, replacement) in [("\"before\"", "\"mid\""), ("\"mid\"", "987654")] {
            let start = source.find(target).unwrap();
            let old_end = start + target.len();
            let new_end = start + replacement.len();
            source.replace_range(start..old_end, replacement);
            let edit = BaseInputEdit {
                start_byte: start,
                old_end_byte: old_end,
                new_end_byte: new_end,
                start_position: BasePoint::new(0, start),
                old_end_position: BasePoint::new(0, old_end),
                new_end_position: BasePoint::new(0, new_end),
            };
            let rope = Rope::from_str(&source);
            cx.update(|window, cx| {
                state.update(cx, |_, cx| {
                    adapter.update(Some(edit), &rope, false, window, cx);
                });
            });
        }

        // Advance past the debounce timer and let the background parse settle.
        cx.background_executor.advance_clock(PARSE_DEBOUNCE);
        cx.cx.run_until_parked();

        let final_rope = Rope::from_str(&source);
        let mut fresh = SyntaxHighlighter::new("rust");
        assert!(fresh.update(None, &final_rope, None));
        let theme = HighlightTheme::default_dark();
        let head_end = source.find('\n').unwrap() + 1;
        assert_eq!(
            adapter.styles(&(0..head_end), theme.as_ref()),
            fresh.styles(&(0..head_end), theme.as_ref()),
            "debounced background parse must highlight the edited macro identically to a fresh parse"
        );
    }
}
