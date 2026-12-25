use crate::input::InputModeKind;
use gpui::{Context, Point, Window};
use sum_tree::Bias;

use crate::input::{
    InputBaseState, MoveDown, MoveEnd, MoveHome, MoveLeft, MovePageDown, MovePageUp, MoveRight,
    MoveToEnd, MoveToNextWord, MoveToPreviousWord, MoveToStart, MoveUp, RopeExt as _, SelectPageDown, SelectPageUp,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MoveDirection {
    Up,
    Down,
}

impl<M: InputModeKind> InputBaseState<M> {
    /// Called after moving the cursor. Updates preferred_column if we know where the cursor now is.
    pub(super) fn update_preferred_column(&mut self) {
        let Some(last_layout) = &self.last_layout else {
            self.preferred_column = None;
            return;
        };

        let point = self.text.offset_to_point(self.cursor());
        let Some(line) = last_layout.line(point.row) else {
            self.preferred_column = None;
            return;
        };

        // Studio: where the caret is drawn, the end of a row at a soft wrap
        // when it was put there as one (`cursor_line_end_affinity`).
        let Some(pos) = line.position_for_index(point.column, last_layout, self.cursor_line_end_affinity) else {
            self.preferred_column = None;
            return;
        };

        self.preferred_column = Some((pos.x, point.column));
    }

    /// The column vertical moves keep, measured now when it is not known:
    /// after an edit it is left unknown, since the layout at that moment
    /// is the old text's. (Studio addition.)
    pub(super) fn ensure_preferred_column(&mut self) {
        if self.preferred_column.is_none() {
            self.update_preferred_column();
        }
    }

    /// Move the cursor to the given offset.
    ///
    /// The offset is the UTF-8 offset.
    ///
    /// Ensure the offset use self.next_boundary or self.previous_boundary to get the correct offset.
    pub(crate) fn move_to(
        &mut self,
        offset: usize,
        direction: Option<MoveDirection>,
        cx: &mut Context<Self>,
    ) {
        self.undo_manager.break_transaction_coalescing();
        // On a character's first byte, whatever the caller worked out: an
        // offset inside one panicked at the next slice of the text. (Studio
        // addition.)
        let offset = self.text.clip_caret(offset.min(self.text.len()), Bias::Left);
        self.cursor_line_end_affinity = false;
        self.selected_range = (offset..offset).into();
        self.scroll_to(offset, direction, cx);
        self.pause_blink_cursor(cx);
        self.update_preferred_column();
        M::hide_context_menu(self, cx);
        M::clear_inline_completion(self, cx);
        cx.notify();
        self.auto_closed_check();
    }

    /// Move the cursor vertically by one line (up or down) while preserving the column if possible.
    ///
    /// move_lines: Number of lines to move vertically (positive for down, negative for up).
    pub(super) fn move_vertical(
        &mut self,
        move_lines: isize,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ensure_preferred_column();
        let Some(new_offset) = self.vertical_offset(move_lines) else {
            return;
        };
        let was_preferred_column = self.preferred_column;
        self.pause_blink_cursor(cx);
        let direction = if move_lines < 0 {
            MoveDirection::Up
        } else {
            MoveDirection::Down
        };
        self.move_to(new_offset, Some(direction), cx);
        // Set back the preferred_column
        self.preferred_column = was_preferred_column;
        cx.notify();
    }

    /// Where the cursor lands `move_lines` display rows away (negative is
    /// up), keeping its column where it can. Split out of `move_vertical`
    /// so a selection can be extended by the same step. (Studio addition.)
    pub(super) fn vertical_offset(&self, move_lines: isize) -> Option<usize> {
        if self.is_single_line() {
            return None;
        }
        let last_layout = self.last_layout.as_ref()?;

        let offset = self.cursor();
        let was_preferred_column = self.preferred_column;

        let mut display_point = self.display_map.offset_to_wrap_display_point(offset);
        // Studio: a caret at a soft wrap drawn as the upper row's end is on
        // that row (`cursor_wrap_row`), so ↓ goes to the row it shows over.
        let row = self.text.offset_to_point(offset).row;
        let on = self.cursor_wrap_row(row);
        if on < display_point.local_row {
            display_point.row -= display_point.local_row - on;
            display_point.local_row = on;
        }

        // Convert wrap row → display row (skips folded rows), move, then convert back
        let current_display_row = self
            .display_map
            .wrap_row_to_display_row(display_point.row)
            .unwrap_or_else(|| {
                self.display_map
                    .nearest_visible_display_row(display_point.row)
            });
        let max_display_row = self.display_map.display_row_count().saturating_sub(1);
        let target_display_row = current_display_row
            .saturating_add_signed(move_lines)
            .min(max_display_row);
        let target_wrap_row = self
            .display_map
            .display_row_to_wrap_row(target_display_row)
            .unwrap_or(display_point.row);

        display_point.row = target_wrap_row;
        display_point.column = 0;
        let mut new_offset = self.display_map.wrap_display_point_to_offset(display_point);

        if let Some((preferred_x, column)) = was_preferred_column {
            // Get display point again to update local_row.
            let mut next_display_point = self.display_map.offset_to_wrap_display_point(new_offset);
            next_display_point.column = 0;
            let next_point = self
                .display_map
                .wrap_display_point_to_point(next_display_point);
            let line_start_offset = self.text.line_start_offset(next_point.row);

            // If in visible range, prefer to use position to get column.
            if let Some(line) = last_layout.line(next_point.row) {
                if let Some(x) = line.closest_index_for_position(
                    Point {
                        x: preferred_x,
                        y: next_display_point.local_row * last_layout.line_height,
                    },
                    last_layout,
                ) {
                    new_offset = line_start_offset + x;
                }
            } else {
                // Not in visible range, use column directly.
                // The column is the line before's, in bytes, so it can
                // fall inside a character of this one. (Studio addition.)
                let max_line_len = self.text.slice_line(next_point.row).len();
                new_offset = self.text.clip_offset(line_start_offset + column.min(max_line_len), Bias::Left);
            }
        }
        Some(new_offset)
    }

    pub(super) fn left(&mut self, _: &MoveLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.pause_blink_cursor(cx);
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor()), None, cx);
        } else {
            self.move_to(self.selected_range.start, None, cx)
        }
    }

    pub(super) fn right(&mut self, _: &MoveRight, _: &mut Window, cx: &mut Context<Self>) {
        self.pause_blink_cursor(cx);
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), None, cx);
        } else {
            self.move_to(self.selected_range.end, None, cx)
        }
    }

    pub(super) fn up(&mut self, action: &MoveUp, window: &mut Window, cx: &mut Context<Self>) {
        if M::handle_context_menu_action(self, Box::new(action.clone()), window, cx) {
            return;
        }

        // One line is the first line and the last: up goes to its start
        // and down to its end, as in a field anywhere else (upstream
        // did nothing). (Studio addition.)
        if self.is_single_line() {
            self.pause_blink_cursor(cx);
            self.move_to(0, Some(MoveDirection::Up), cx);
            return;
        }

        if !self.selected_range.is_empty() {
            self.move_to(
                self.previous_boundary(self.selected_range.start.saturating_sub(1)),
                Some(MoveDirection::Up),
                cx,
            );
        }
        self.pause_blink_cursor(cx);
        // On the first line, up goes to the start of the text, as inputs
        // generally do. (Studio addition.)
        if self.display_row_of_cursor() == Some(0) {
            self.move_to(0, Some(MoveDirection::Up), cx);
            return;
        }
        self.move_vertical(-1, window, cx);
    }

    pub(super) fn down(&mut self, action: &MoveDown, window: &mut Window, cx: &mut Context<Self>) {
        if M::handle_context_menu_action(self, Box::new(action.clone()), window, cx) {
            return;
        }

        if self.is_single_line() {
            self.pause_blink_cursor(cx);
            self.move_to(self.text.len(), Some(MoveDirection::Down), cx);
            return;
        }

        if !self.selected_range.is_empty() {
            self.move_to(
                self.next_boundary(self.selected_range.end.saturating_sub(1)),
                Some(MoveDirection::Down),
                cx,
            );
        }

        self.pause_blink_cursor(cx);
        // On the last line, down goes to the end of the text. (Studio addition.)
        let last = self.display_map.display_row_count().saturating_sub(1);
        if self.display_row_of_cursor() == Some(last) {
            self.move_to(self.text.len(), Some(MoveDirection::Down), cx);
            return;
        }
        self.move_vertical(1, window, cx);
    }

    /// The display row (folds skipped) the cursor is on, or None before the
    /// first layout. (Studio addition.)
    pub(super) fn display_row_of_cursor(&self) -> Option<usize> {
        self.last_layout.as_ref()?;
        let point = self.display_map.offset_to_wrap_display_point(self.cursor());
        Some(
            self.display_map
                .wrap_row_to_display_row(point.row)
                .unwrap_or_else(|| self.display_map.nearest_visible_display_row(point.row)),
        )
    }

    pub(super) fn page_up(&mut self, _: &MovePageUp, _: &mut Window, cx: &mut Context<Self>) {
        self.page(false, false, cx);
    }

    pub(super) fn page_down(&mut self, _: &MovePageDown, _: &mut Window, cx: &mut Context<Self>) {
        self.page(true, false, cx);
    }

    pub(super) fn select_page_up(&mut self, _: &SelectPageUp, _: &mut Window, cx: &mut Context<Self>) {
        self.page(false, true, cx);
    }

    pub(super) fn select_page_down(&mut self, _: &SelectPageDown, _: &mut Window, cx: &mut Context<Self>) {
        self.page(true, true, cx);
    }

    /// The row a byte of the text is drawn on. (Studio addition.)
    pub(super) fn display_row(&self, at: usize) -> usize {
        let p = self.text.offset_to_point(at);
        self.display_map.buffer_pos_to_display_pos(crate::input::BufferPoint::new(p.row, p.column)).row
    }

    /// A page down or up, the caret and the view by as much, so the caret
    /// stands where it stood in the view. Upstream moved the caret alone, and
    /// a page up from the view's foot moved the text by nothing. (Studio
    /// addition.)
    fn page(&mut self, down: bool, extend: bool, cx: &mut Context<Self>) {
        if self.is_single_line() {
            return;
        }
        let Some(line) = self.last_layout.as_ref().map(|l| l.line_height) else { return };
        let rows = ((self.input_bounds.size.height / line) as isize - 1).max(1) * if down { 1 } else { -1 };
        self.ensure_preferred_column();
        let Some(offset) = self.vertical_offset(rows) else { return };
        let (column, at) = (self.preferred_column, self.scroll_handle.offset());
        if extend {
            self.undo_manager.break_transaction_coalescing();
            self.select_to(offset, cx);
        } else {
            self.pause_blink_cursor(cx);
            self.move_to(offset, None, cx);
        }
        self.preferred_column = column;
        // Where the caret was out of sight it is brought in, as by any key.
        let row = line * self.display_row(self.cursor()) as f32;
        let least = (self.input_bounds.size.height - self.scroll_size.height).min(gpui::px(0.));
        let y = (at.y - line * rows as f32).clamp(least, gpui::px(0.));
        if row + y >= gpui::px(0.) && row + y + line <= self.input_bounds.size.height {
            self.deferred_scroll_offset = Some(gpui::point(at.x, y));
        }
        cx.notify();
    }

    pub(super) fn home(&mut self, _: &MoveHome, _: &mut Window, cx: &mut Context<Self>) {
        self.pause_blink_cursor(cx);
        let offset = self.start_of_line();
        self.move_to(offset, Some(MoveDirection::Up), cx);
    }

    pub(super) fn end(&mut self, _: &MoveEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.pause_blink_cursor(cx);
        let offset = self.end_of_line();
        self.move_to(offset, Some(MoveDirection::Down), cx);
        self.cursor_line_end_affinity = true;
        // Studio: the column ↑ and ↓ keep is the row's end, where the caret
        // is drawn, not the next row's start the same byte also is.
        self.update_preferred_column();
    }

    pub(super) fn move_to_start(
        &mut self,
        _: &MoveToStart,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_to(0, None, cx);
    }

    pub(super) fn move_to_end(&mut self, _: &MoveToEnd, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.text.len(), None, cx);
    }

    pub(super) fn move_to_previous_word(
        &mut self,
        _: &MoveToPreviousWord,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A selection is let go from its start going back and from its
        // end going on, as the Mac's fields do. (Studio addition.)
        let offset = self.previous_start_of_word(self.selected_range.start);
        self.move_to(offset, None, cx);
    }

    /// The suggestion's next word, where one stands after the caret; otherwise the key is what it is without one. (Studio addition.)
    pub(super) fn take_next_word(
        &mut self,
        _: &super::TakeNextWord,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !M::has_inline_completion(self) || !M::accept_inline_word(self, window, cx) {
            cx.propagate();
        }
    }

    pub(super) fn move_to_next_word(
        &mut self,
        _: &MoveToNextWord,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let offset = self.next_end_of_word(self.selected_range.end);
        self.move_to(offset, None, cx);
    }
}
