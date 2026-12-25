# Vendored gpui-component

Source: https://github.com/longbridge/gpui-component
Revision: fd3bc2bbb8a2c4dfe268c1475682476ada54cd0c (the rev the app pinned before vendoring)
Crates: crates/ui (gpui-component), crates/base (gpui-base), crates/macros
(gpui-component-macros), crates/assets (gpui-component-assets), copied as they
are from that revision, with the upstream LICENSE-APACHE beside them. The
workspace Cargo.toml here is a trimmed copy of upstream's (the four members,
the shared dependency table, the lints) so the crates build unchanged.

The app's root Cargo.toml takes these over the git source with a `[patch]`
section, so a `git`+`rev` dependency in a crate manifest still names where the
code came from while the build uses the copies here.

## Changes made here

Each is marked `(Studio addition.)` in the source, so a diff against the
upstream revision finds them.

1. `crates/ui/src/text/style.rs`: `TextViewStyle` gains
   `strong_font_weight: Option<FontWeight>` (strong text was hard-coded to
   `FontWeight::BOLD`) and `inline_code_font_family: Option<SharedString>`
   (inline code inherited the paragraph's face; only fenced blocks were mono),
   with builders and `PartialEq`/`Default` entries.
2. `crates/ui/src/text/node.rs`: strong text takes the weight from the
   style at both mark-to-highlight sites; `Paragraph::render` collects the
   inline code ranges beside the highlights and hands them to `Inline`.
   The inline-flow path (a paragraph mixing images and text) is left as
   upstream has it, so inline code beside an image keeps the paragraph's face.
3. `crates/ui/src/text/inline.rs`: `Inline::with_mono(family, ranges)`;
   `request_layout` draws a highlighted run in that family when it lies
   inside one of the ranges (`combine_highlights` only splits at mark
   edges, so a run is wholly inside or outside a code span).
4. `crates/base/src/input/base/movement.rs`: Up on the first display row
   moves to the start of the text and Down on the last to the end, as
   inputs generally do; `display_row_of_cursor` is the helper.
5. `crates/base/src/scrollbar.rs`: `FADE_OUT_DELAY` 1.0 and
   `FADE_OUT_DURATION` 1.5 (upstream 2.0 and 3.0), so the scrollbar goes a
   second after the last scroll instead of two. The fade's opacity is
   taken over its own length (`1 - t²`, `t` from 0 to 1 across the half
   second): upstream's `1 - (seconds past the delay)^10` only fades when
   the fade is a second long, and over half a second held the bar at
   full strength and then cut it.

6. `crates/ui/src/text/style.rs`, `inline.rs`, `node.rs`,
   `format/markdown.rs`, `text_view.rs`: the rounded plate behind inline
   code. `TextViewStyle::inline_code_chip: Option<(Hsla, Hsla)>` is its
   fill and border; with it set, `inline_code_highlight` leaves the flat
   background off, `Paragraph::render` hands the code ranges to
   `Inline::with_chip`, and `Inline::paint_code_chips` paints one rounded
   quad per line of each span before the text, 1.35 times the font size
   tall and centred on the line. A text run has no padding, so the
   markdown parser sets every inline code span between three `CODE_PAD`
   characters (U+202F) at each end (`CODE_PADS`), outside the code mark:
   the plate takes in the nearest one as its padding and the other two
   are its margin. The parser runs before the view's style is known, so
   the spaces are set whether or not a plate is asked for. The view's
   Copy action takes them out of the copied text again. Code that begins
   or ends a line of a paragraph has word joiners (U+2060) in its margin's
   place (`style.rs`, `settle_code_edges`, called by `Paragraph::render`),
   and its plate stops at the text's edge; a formula's room
   (`math.rs`, `room`) opens with a word joiner.

7. `crates/base/src/input/base/kind.rs`, `input/textarea/mod.rs`: a
   textarea can colour ranges. `TextareaMode::Extras` is `TextareaExtras`
   (upstream `()`), one layer of `TextDecoration`s the renderer already
   composes for every mode, and `TextareaState::set_marks` replaces them.
   Not tracked across edits: the application sets them again on change.

8. `crates/base/src/input/base/movement.rs`, `state.rs`: ⇧↑ and ⇧↓ extend
   the selection by one display row in the cursor's column. Upstream's
   `select_up` went to the end of the line before and `select_down` past
   the end of this one, lines of the buffer, so in a wrapped text one
   press took a whole paragraph. `move_vertical` is split so the step it
   computes (`vertical_offset`) serves both; `column_for_selecting` fixes
   the column when a selection starts.
   In a field of one line ⇧↑ selects to the start of the text and ⇧↓ to
   its end, as Up and Down alone go there (4); upstream does nothing.
9. `crates/base/src/input/base/element.rs`, `state.rs`: the view follows
   the cursor as far as it went. `layout_cursor` stepped the scroll one
   line per change of selection, which keeps up with typing and leaves
   the cursor out of sight after a paste or a dictated paragraph; it now
   scrolls by what it takes, and places a cursor on a line that is not
   laid out by the wrap map's row instead of its paragraph's first row.
   `paste` no longer calls `scroll_to`, which measured against the layout
   from before the paste and overrode the element's answer.

10. `crates/base/src/input/base/state.rs`, `movement.rs`: Up and Down
    after typing keep the cursor's column. `replace_text_in_range`
    measured the preferred column right after the edit, against the
    layout of the text before it, which gave none (or a stale one) and
    sent the next Up to the start of the row above. The column is left
    unknown at an edit and measured when a vertical move needs it
    (`ensure_preferred_column`).

11. `crates/base/src/input/base/state.rs`, `movement.rs`: Up and Down in
    a single-line input go to the start and the end of the text. Upstream
    registers the two actions only on a textarea and returns early for a
    single line, so the keys did nothing in a field.

12. `crates/ui/src/text/inline.rs`: a right click on text selects the
    word under it, as a double click does, unless the press is inside
    what is selected already. Upstream's handler takes the left button
    only, so a menu opened at a right click had nothing to copy.

13. `crates/ui/src/text/node.rs`: a code block's actions
    (`code_block_actions`) show while the pointer is on the block.
    Upstream draws them all the time.

14. `crates/base/src/input/base/state.rs`: three small doors for the
    composer's spelling and capitals. `replace_bytes` replaces a byte
    range as one undo step and sets the cursor; `offset_at` is
    `index_for_mouse_position` made public; `composing` says whether an
    input method has marked text.

15. `crates/ui/src/input/input.rs`, `textarea.rs`, `editor.rs`: `on_secondary_click`
    hands a right click to the application and shows no native menu, so
    an input's menu can be the window's own. `secondary_click_at` in
    `crates/base/src/input/base/state.rs` makes that click from code,
    through the same path the mouse takes, for a probe.

16. `crates/ui/src/tooltip.rs`: `ManagedTooltipExt` is public, so an
    element of the application's own gets the tooltip a `Button` has
    (`managed_tooltip`). gpui's plain `.tooltip` appears and goes from
    one frame to the next and does not slide along a row.

17. `crates/base/src/input/base/element.rs`, `state.rs`: a folded line
    ends in dots ("⋯", in the text's colour at less than half strength,
    after the last word of its last wrapped row), as VS Code's does;
    upstream marks a fold in the gutter only. `toggle_fold_at` folds a
    line from code, for a probe.

18. `crates/base/src/input/base/state.rs`: `set_next_line_indent` hands
    the application the line up to the caret and the last line with
    words above it at Enter in a code editor, and takes the new line's
    indent from it (`asked_indent`). Upstream repeats the indent of the
    line above, which is wrong after Python's `:` or an opening bracket.

19. `crates/base/src/input/base/state.rs`, `element.rs`,
    `crates/ui/src/input/mod.rs`: `GutterMark` and `set_gutter_marks`, a
    bar or a wedge in a code editor's margin between the line numbers
    and the fold marks, in a colour the application gives, and the same
    marks small along the editor's right edge. A click on one is handed
    to the application with the mark's `id` (`set_gutter_click`), taken
    in the capture phase so the margin's own click does not also run.
    Upstream's margin has numbers and folds only.

20. `crates/base/src/input/base/element.rs`, `state.rs`,
    `editor/display_map/display_map.rs`, `crates/ui/src/input/input.rs`:
    a code editor's margin and right edge, as VS Code has them.
    - `MARK_LANE`: room between the line numbers and the fold marks, so
      a `GutterMark` stands clear of both. The margin is otherwise
      drawn in: `LINE_NUMBER_RIGHT_MARGIN` 2 and the fold mark's box 14
      (upstream 10 and 18), and the lane 8 with a mark 4 into it
      (`MARK_INSET`), so the text starts 24 points after its line
      number; an editor with no fold marks keeps upstream's ten
      (`PLAIN_GUTTER_GAP`). The numbers take as many columns as the
      last line's has, two at the least (`layout_line_numbers`;
      upstream one more, empty, at their left, where the editor's
      padding already is).
    - The fold marks are plain chevrons (upstream: ghost buttons with a
      plate under the pointer and on a folded one), shown while the
      pointer is in the margin and not on the cursor's line, and they
      fade in and out (`fold_fade`, `FOLD_FADE`).
    - A click on one moves the fold (`toggle_fold_moving`, `FoldAnim`,
      `FoldMove`) over `FOLD_MOVE`. Opening, its lines are uncovered
      from their head while the lines under them slide down. Closing,
      its lines go at once and the lines under them slide up from where
      they were: the editor lays out only what is in view, so the lines
      a long fold brings into view are not there to draw until it is
      made. The cursor, the selection and the indent guides are not
      drawn for that moment.
    - `RULER_WIDTH`: a code editor's scrollbar is that wide and square
      with eased corners, and under it, in the same strip and placed as
      its thumb is, the marks are drawn by row as wrapped, with the
      cursor's line a thin line across.
    - `crates/base/src/scrollbar.rs`: a click on the track puts the
      thumb's middle on the click all the way down (upstream scaled by
      everything that scrolls, not by what there is to scroll, and
      overshot more the lower the click), for every scrollbar; and
      `click_when_hidden`, which the code editor sets, takes that click
      when the bar has faded too.
    - A markdown `list` node is not a fold candidate
      (`crates/ui/src/highlighter/input_adapter.rs`): it starts on the
      line its first item does, and upstream's one-candidate-a-line
      folded the whole list from that item's mark.
21. `crates/ui/src/highlighter/delimited.rs` (new), `mod.rs`,
    `input_adapter.rs`: the languages `csv` and `tsv` get a highlighter
    with no grammar behind it, which gives each column one of ten of the
    theme's syntax colours in turn, as the Rainbow CSV extension does.
    It reads the whole text again at each change, since a quoted field
    may hold the separator and line breaks.
22. `crates/base/src/input/base/state.rs`: `undo_step` and `redo_step`,
    undo and redo for an owner that edits the value from outside the
    field with `replace_bytes` (a table's cell).
23. `crates/base/src/input/editor/search.rs`: a field that is not
    `searchable` passes ⌘F on (`cx.propagate()`), where upstream ended
    it there. The window's find is bound to the same key, and with the
    keyboard in the composer it never heard it. ⌘⇧F, Replace, likewise:
    the window's files panel is bound to it.
24. `crates/ui/src/highlighter/input_adapter.rs`: a text parsed for
    the first time gets 60 ms before the first draw (upstream: the 2 ms
    a keystroke gets) and, past that, a background parse with no wait
    before it (upstream: the 150 ms that follows typing). A file opened
    was drawn in one colour for a moment first.
25. `crates/base/src/input/base/state.rs`: `select_word_at`, the word
   under a point selected as a double click selects it, for a right
   click in the file's editor to offer Copy for the word under it, as a
   conversation's does.
26. `crates/base/src/text_selection.rs`: `WindowSelectionState::end`
   ends the press too (`mouse_down_prepared`). A click handler that
   swallows the mouse-up calls `TextSelection::end` in its place, and
   the press stayed "prepared": every later press skipped the clearing,
   and a word selected by a double click in such a pane stayed selected.
   The test is in `crates/ui/src/text/window_selection.rs`
   (`click_clears_double_click_selection_where_clicks_are_swallowed`).
   The crates' tests are run from this folder with the app's
   `Cargo.lock` copied beside its `Cargo.toml`, for the pinned gpui,
   and a `themes/aurora.json` holding `{}`, which a test reads and the
   copy does not have; neither is kept. Since gpui is built from
   `vendor/gpui`, they are run in a copy of this folder whose
   `Cargo.toml` ends with the app's patches of gpui, `block` and
   `proc-macro-error2`, pointing at the app's `vendor/`: without them the
   copy builds gpui from git beside the patched one, and nothing compiles.

27. `crates/ui/src/text/node.rs` (`CodeBlock::render`): a code block's
   lines wrap at its room, as upstream has them. Tried and dropped: no
   wrap and a sideways scroll, where a long line was read a screen at a
   time.
28. `crates/ui/src/text/node.rs` (`render_wrap_table`): a column is never
   narrower than its longest word, up to a number of letters that is
   less with more columns. Columns are sized by the length of their text
   alone, so a column of short words beside one of long text was given
   so little that a word broke in its middle.
29. `crates/base/src/input/base/state.rs` (the input's `on_action` list):
   `select_up` and `select_down` are listened for in a field of one line
   too, not a textarea only. Both had a branch for one line (change to
   `select_up`, above) that no key reached, so ⇧ with up or down did
   nothing in any name, search or find field.
30. `crates/base/src/tooltip.rs` (`TooltipOverlay::claim`, the canvas in
   its `render`), `crates/ui/src/tooltip.rs` (`managed_tooltip`'s
   prepaint): a trigger drawn with the pointer on it claims the tooltip
   each frame, and one nobody claimed, with no hide on its way, goes.
   gpui sends a hover's end only to an element it still draws, so a
   tooltip whose trigger went (a sheet closed under the pointer, or a
   show that landed after its trigger had gone) stayed for good.
31. `crates/ui/src/text/node.rs` (`code_drag`, `CodeDrag`): a selection
   dragged to a wide table's left or right edge scrolls the table that
   way, a step a frame, longer the further past the edge the pointer is.
   It begins only with a press on the text and a move with the button
   held, so the scrollbar is left alone. The end of the selection
   that follows the pointer is read against the text where it now
   stands, so the selection grows as the table scrolls; the end that
   was put stays on its words (85).
32. `crates/ui/src/highlighter/highlighter.rs`
   (`MAX_INLINE_INJECTION_PARSES`): markdown's inline content is parsed
   a block at a time, up to a budget of its own, past which the rest are
   one combined layer as upstream has them all. Combined, an emphasis
   opened in one paragraph closed in another (two Quarto includes,
   `_a.html` and `_b.html`, set the page between them in italics), which
   CommonMark never allows. The test is
   `test_markdown_emphasis_does_not_cross_blocks`.
33. `crates/ui/src/text/markdown_ext.rs`
   (`MarkdownExtensions::parse_options_with`): a view's parse options
   can be changed over GFM's, for the conversation, which turns off what
   chat text sets off by accident (`docs/conversation.md`).
34. The code editor's find. `crates/ui/src/input/overlay.rs`: the panel is shown anew when it opens (`SearchSession::opened`), not whenever the query changes; the panel's own typing changed it, the field was selected again at each letter, and the next letter replaced it. It is still drawn while it closes (`closing`, `closed_at`). `crates/base/src/input/editor/search.rs`: the matcher is a regular expression (`SearchOptions`: case, whole word, regex), escaped unless regex is on, case folded beyond ASCII, and a replacement fills `$1` from its match (`replacement_for`); upstream had one literal through AhoCorasick. `crates/ui/src/input/search.rs`: the panel drawn as the window's find bar, after VS Code's (a chevron for the replace row, the toggles in the field, ↩ and ⌘↩ in the replace field, ⌥⌘C, ⌥⌘W, ⌥⌘R), moving as it opens and closes over its measured height, two rows in a narrow pane; ⌘F in it closes it. Its room around the card is inside the box that closes: padding is the least a box shrinks to, and the close stood still at it before the panel went. `crates/base/src/input/base/state.rs`: Replace is ⌥⌘F, since ⌘⇧F is the window's. Escape in a field whose card is open closes the card and is not passed on (`escape`); passed on, it reached the window, which took it to stop the turn running.
35. `crates/ui/src/tooltip.rs` (`set_label`, `label`): the application
   says how a hover's label is drawn, so the toolkit's own labels (the
   find panel's) draw their keys as the application's do.
36. `crates/ui/src/text/node.rs` (a heading's size): a
   `heading_base_font_size` of zero is the text's own size where the
   view stands, so headings grow with the words under them; from a
   fixed base they stayed as they were when the text was set larger.
37. `crates/ui/src/text/find.rs` (`TextFind`), `text_view.rs`
   (`TextView::find`), `inline.rs`: words found in a text view. The
   application hands the view a shared `TextFind`; each run paints its
   matches behind its letters as it paints (the current one in the
   selection's colour, the others in a grey of it), numbered in the
   order the view paints, and records where the current one stands.

38. `crates/base/src/input/editor/pairs.rs` (`AutoPairs`, `Typed`),
   `base/state.rs` (`set_auto_pairs`, `auto_closed`), `base/movement.rs`:
   in a code editor with the language's pairs set, an open typed puts
   its close after the caret, as VS Code does and only where it does
   (at a line's end or before what ends a term, a quote not after a
   word nor inside a string begun on the line, a bracket not where a
   close further on lacks its open); a close typed where the editor put
   that close steps over it; Backspace between the two takes both; and
   an open typed over a selection puts the pair around it, the
   selection kept. The closes the editor put in are tracked by offset,
   moved with each edit, and let go for good once the caret leaves the
   pair, as VS Code lets its go, so a close typed by hand is never
   stepped over and never taken with Backspace. Typed only: a paste,
   the editor's own edits and an input method composing go in as they
   are.

39. `crates/ui/locales/ui.yml` (`Input`): Cut, Copy, Paste and Select All in Japanese, Korean, French, German and Spanish, the words of a field's menu, so it speaks every language the app's window does (`emaki-app/src/i18n.rs`). Upstream has English and Chinese. The product's copy has the same words (its change 31).

40. `crates/ui/src/highlighter/input_adapter.rs` (`hides_words`): a fold is offered only where it hides a line with something on it. A fold keeps its first and last lines and hides those between, and a node that ends at the start of a line (markdown's HTML block, a paragraph) takes the blank line after it along, so a one-line HTML block's chevron hid that blank line and nothing else.

41. `crates/base/src/scrollbar.rs` (prepaint): off a Mac the thumb's place and length come from the offset held to the scroll range, so the thumb stands at its end with its length while the content runs past (it shrank and grew there at every step, and shook); on Windows the thumb is a thin line until the pointer is on the bar or it is dragged, as Windows 11's own bar is.

42. `crates/ui/src/highlighter/registry.rs` (`LanguageRegistry::language`): a name in braces is a Quarto or R Markdown chunk's (`{r setup, echo=FALSE}`, `{python}`, `{=html}`), and its language is the first word inside, lowercased. Looked up as written, a chunk had no colors in the editor or in the markdown view.

43. `crates/ui/src/text/find.rs` (`HeadingSpots`), `text_view.rs` (`TextView::headings`), `state.rs`, `node.rs` (the heading's paint): a view handed a `HeadingSpots` keeps where each heading was painted, in the order the document paints them, as `TextFind` keeps where its match was; an outline goes to a heading by it.

44. `crates/base/src/text_selection.rs` (the mouse-move listener in `paint_text_selection`): a move with the left button up ends the drag, as a release would. The release does not always come: on Windows a press on the window's frame is handed to the window as a mouse-down and the system's resize or move keeps the release, and every later move went on selecting until a click. A test (`a_move_with_the_button_up_ends_a_drag_whose_release_was_lost`) holds it.

45. `crates/base/src/input/base/state.rs` (`InputState::line_top`): how far down the text a buffer line begins, soft wraps and folds counted as scrolling to the caret counts them, and the view's height, so a caller can scroll a line to a place of its own choosing. The app's structure glides a heading to a third of the way down the file's editor with it.

46. `crates/base/src/input/base/state.rs`, `movement.rs` (`previous_start_of_word`, `next_end_of_word`): a word step goes from the place it is handed. ⌥⇧← and ⌥⇧→ (Ctrl off a Mac) go from the caret, so a selection made rightward is taken back a word at a time; upstream went from the selection's start, and the first ⌥⇧← dropped the selection and took the word before it. ⌥← lets a selection go from its start and ⌥→ from its end, as the Mac's fields do. A test (`word_steps_go_from_the_caret`) holds it.

47. `crates/ui/src/text/style.rs` (`TextViewStyle::front_matter`), `node.rs` (`render_fields`): a view told its text opens with a file's header of fields, written by the caller as a two-column table, draws that table as rows: a field a row, the key in a quiet column as wide as the longest, keys and values in the mono face, a hairline between rows, and no card of its own (the band around them is the caller's). The cells are the table's own, so a selection runs through them.

48. `crates/ui/src/text/style.rs` (`TextViewStyle::chunk_words`, `chunk_icons`), `node.rs` (`CodeBlock::render`, `ChunkFold`, `chunk_label`, `chunk_icon`): a Quarto or R Markdown chunk (a fence whose language is in braces) has a head row, a chevron, its language's mark from the caller's icon folder and its name, and folds by itself at a click on it: what is under the head closes to it over a moment off the chunk's own clock, by its height as last drawn, kept by keyed state named for what the chunk holds. The hover labels are the caller's words.

49. `crates/ui/src/text/format/quarto.rs` (new), `markdown.rs` (`blocks_of`, `reparse`, `parse_inlines`), `markdown_ext.rs` (`MarkdownExtensions::quarto`), `node.rs` (`BlockNode::Div`, `DivAttrs`, `Heading::attrs`, `ImageNode::align` and `caption`, `TextMark::attr`, `render_div`), `inline.rs` (`with_attr_chip`), `Cargo.toml` (`regex`): Quarto's syntax over markdown, read when the extensions say so. A paragraph is cut at fence lines (`::: {.class}`, `:::`), the pieces between read again on their own with their spans where they stand, and what an open and its close hold nested into a `Div`, drawn by its class (callouts, columns, `layout-ncol`, centering, `.hidden`, else a chip and a hairline). Attributes after a heading go on the heading, after a picture set its width and place, after a link or span are dropped, the span unwrapped. A picture alone in a paragraph is a figure with its alt text as caption, placed by its margins in a block. A raw `{=html}` block or inline is parsed as HTML. Math (`$…$`, `$$`) is read when Quarto's syntax is (`MarkdownExtensions::parse_options`) and drawn as Unicode (`quarto::tex`), display math in a centered block. A `.panel-tabset` is tabs (`render_tabset`, `TabSet`). A heading's attributes and a div's are paragraphs of their own (`Heading::attrs`, `Div::chip`), selectable, drawn as quiet chips. A shortcode left over, and an attribute set, is a quiet chip: inline code in muted ink on a plate of the muted color. Tests at the module's foot (`quarto::tests`) hold it; `cargo test -p gpui-component --lib quarto` in a copy of this folder with the app's `Cargo.lock` runs them. A number in dollars with another right after them is money and not math (`is_money`).

50. `crates/ui/src/text/inline_flow.rs` (`request_layout`): the paragraph's text style and line height are taken as the layout is requested and handed to the measure closure. The closure runs when the window lays the whole tree out, where the style on the stack is the root's: measured in that font and painted in the paragraph's, a wider face (the conversation's serif) wrapped every line's last words onto a line of their own, drawn over the next, in any paragraph with a picture among its words.

51. `crates/ui/src/text/node.rs` (`LinkMark::raw`, `NodeContext::source`), `format/markdown.rs`, `inline.rs` (`right_clicked_link`), `state.rs` (`TextViewMultiClickKind::Link`): a link keeps the markdown it was written as, and a right click on one selects the whole link and keeps it, with its words, for the caller's menu to take.

52. `crates/ui/src/text/math.rs` (new), `markdown_ext.rs` (`MarkdownExtensions::math`), `format/quarto.rs` (`math_node`, `inline_math`, `display_math`), `format/markdown.rs`, `node.rs` (`InlineNode::math`, the paragraph's display line, `selected_run_text`, `emit_run`), `inline.rs` (`with_math`, `paint_math`), `inline_flow.rs` (`MathRooms`): math set as pictures by a typesetter the caller hands the markdown extensions (`MathFace`), asked while the text is parsed. A formula stays a piece of its line's text, a room of no-break spaces in the caller's math face with its picture painted over it on the line's baseline, so it wraps, selects, finds and copies (as its source) with the words; on a line of its own it is a line as tall as its picture with its `\tag{n}` at the right. Without a face it is the Unicode it was before.

53. `crates/ui/src/text/node.rs` (`render_callout`, `render_div`), `style.rs` (`TextViewStyle::callout_icons`): a Quarto callout's options (`appearance`, `icon`, `collapse`, folding on the chunk's clock) and its kind's icon; theorem-like divs, proofs and column classes drawn as their words with no chip.

54. `crates/ui/src/text/format/quarto.rs` (`margin_rows`, `MARGIN_ROW`, `is_margin`, `is_column`), `format/markdown.rs` (`ast_to_document`), `node.rs` (`render_div`): a Quarto document with margin notes set in two columns, each block of the text a row with the notes beside it, the notes wrapping under it where the pane is narrow.

55. `crates/ui/src/text/inline.rs` (`Spots`, `layout_selections`, `text_line_bounds`, `paint_chips`, the mouse-move listener): where each character of a run is, found in one walk of its lines for indices in rising order. `TextLayout::position_for_index` walks the line from its start for each index, and the selection's band, the text's boxes for the selection layer and the code plates asked it twice a character every frame, so a paragraph cost its length squared: 70% of a frame with a long document open. A run wholly above or below what shows has no text boxes. A run draws again under the pointer only when the link under it changes, not at every letter crossed. A line whose glyphs are not in the text's order asks `position_for_index` as before. `the_walk_puts_each_index_where_the_layout_does` holds it.

56. `crates/ui/src/text/node.rs` (`CodeBlock::render`): a code block's actions are made for the block under the pointer only (`on_hover`, keyed state), not for every block at opacity 0: a document of a hundred chunks built a copy button view each every frame.

57. `crates/ui/src/text/find.rs` (`KeptViews`, `TextFind::case_sensitive`), `text_view.rs` (`TextView::kept`), `selection_adapter.rs` (`keep`), `crates/base/src/text_selection.rs` (`TextSelectionHandle::keep_registered`): text views inside a view the caller draws from gpui's cache (`AnyView::cached`) stay in the window's selection. A view registers as it paints and one that did not register in a frame was taken for gone, its selection cleared and its state notified, which threw the cache away every other frame and left nothing to start a selection on. The caller holds a `KeptViews`, hands it to each view, and calls `keep` in a frame the cache is drawn from.

58. `crates/ui/src/text/text_view.rs` (`TextView::text`): the text of a view made from a state the caller keeps (`TextView::new`), set as it is laid out and after its markdown extensions, so the state is parsed once with them.

59. `crates/base/src/input/editor/search.rs` (`InputBaseState::close_search`): the find closed with a match current selects that match, so the caret is where the find came to, as VS Code and Sublime Text leave it. Upstream leaves the caret where it was before the find opened.

60. `crates/base/src/input/editor/search.rs` (`InputBaseState::find_from_selection`), `crates/base/src/input/base/state.rs` (`fold_at_caret`, `unfold_all`, `extend_selection_to`), `crates/ui/src/input/search.rs` (`FindNext`, `FindPrevious`, ⌘G and ⇧⌘G, F3 and ⇧F3 off a Mac, in `SearchPanel`): what Sublime Text's keys need of the editor (the app's `sublime.rs`): the query's next or previous match from the selection, the panel open or not, the matches found again in the text as it is; the section around the caret folded or opened as a click on its mark does; every fold opened; the selection's moving end moved with the other kept.

61. `crates/base/src/input/editor/search.rs` (`open_search`, `set_search_query`): the find begins at the selection, or the caret, and the match it is on is the first from there as the query changes, as VS Code's and Sublime Text's are. Upstream began at the top of the view, and a query typed went back to the first match, so a word selected lower down was not the match the find was on.

62. `crates/base/src/input/base/state.rs` (`cursor_wrap_row`, `start_of_line`, `end_of_line`), `movement.rs` (`update_preferred_column`, `end`, `vertical_offset`): ⌘→ on a row that wraps stops after its last word, the spaces it broke at left; and a caret at a soft wrap put there as a row's end is on that row, as it is drawn, for ⌘←, ⌘→, and the column and row ↑ and ↓ start from. Upstream went past the spaces to the next row's start, where the caret was drawn a space past the word, ⌘← went to the start of the whole line and ↓ two rows down.

63. `crates/base/src/scrollbar.rs` (`SETTLE`, `born`, the state's first value): a bar drawn anew starts from its scroller's offset, and for `SETTLE` after it takes a change of the offset as where it starts, not as a scroll. A scroller kept between draws (the app's outline, in a drawer that comes and goes) showed its bar each time it came, and again as it moved itself to the entry in view.

64. `crates/base/src/input/base/movement.rs` (`move_to`, `vertical_offset`): the caret is put on a character's first byte, whatever offset it is moved to. ↑ or ↓ onto a line not laid out kept the line before's column in bytes, which could fall inside a character (CJK, an emoji, an accent), and the next letter typed or Enter sliced the text there and the app aborted.

65. `crates/ui/src/text/state.rs` (`parse_content`, `parse_unguarded`, `SYNC_PARSE_MOST`, `ParseMode::Replace`): the parse runs under `catch_unwind`, and a text the markdown crate panics on is parsed again as one block of code; a full replacement longer than `SYNC_PARSE_MOST` is parsed by the background task and shown when done, not on the main thread. A panic in the parse aborted the app from either thread, and a long table in a markdown file held the window for seconds as it opened.

66. `crates/base/src/input/base/state.rs` (`replace_text_in_range`, the input method's `replace_and_mark_text_in_range`, `replace_bytes`, `on_chars`): before any text goes in, the selection and the marked range are put on characters' starts, and so is the range a caller replaces. A caret inside a character (one left by ↑ or ↓ onto a line not laid out, number 64) made the next letter typed slice the text there; the panic could not unwind out of AppKit's `insertText:`, and the app aborted. This was the crash a v0.3.2 user hit while typing in the file's editor.

67. `crates/base/src/input/base/state.rs` (`scroll_to`): the row an offset is scrolled to is its wrapped row from the display map. Upstream added the row within its line from the last layout, which has only the lines in view, so an offset deep in a long paragraph out of view scrolled to the paragraph's first row: the find's first step to a single match stopped short of it, and the second step found it. A test (`test_scroll_to_offset_in_wrapped_line_out_of_view`) holds it.

68. `crates/ui/src/text/node.rs` (`render_list_item_row`): an item of a list that is not numbered is marked by a hairline, a short thin line at the middle of its first line in the quiet ink, shorter below the first depth, in place of upstream's "•", "◦" and "▪". A numbered list keeps its numbers (`list_item_prefix`).
69. `crates/ui/src/text/node.rs` (the display formula's `math-room`): its sideways scroller takes a sideways stroke only (`restrict_scroll_to_axis`). An up-and-down wheel over a formula wider than its room slid it across while the conversation scrolled under it.

70. `crates/ui/src/text/node.rs` (`render_scroll_table`), `style.rs` (`TextViewStyle::table_ground`): the scroll layout of a table, which the app opts into. The frame is as wide as the columns' text and no wider, up to the room, and stays still while the rows scroll inside it; upstream framed the track, whose edges scrolled away, and stretched every table across the line. A column is never narrower than its longest word, measured, and every measured width has two pixels of slack: a column exactly a word's width broke it on a fraction. Where more lies past an edge the rows fade into `table_ground` there, the scrollbar shows under the pointer, and a selection dragged to an edge scrolls the table (`code_drag`). `overflow-x: scroll` on `table` chooses the layout and is not set on the viewport, where gpui scrolled it by an up-and-down wheel too.

71. `crates/base/src/text_selection.rs` (`letter_box`, `selection_range_for_run`), `crates/ui/src/text/inline.rs` (`drawn_at`, the selection, `text_line_bounds`, `paint_selection`, `paint_range`, the code plates): the first letter of a wrapped line is where it is drawn, at that line's start. gpui's `position_for_index` puts the index where a line wraps at the end of the line above, where a caret there goes, so a selection begun on a wrapped line left its first letter out, and one beginning at that letter was painted from the end of the line above.

72. `crates/base/src/input/base/state.rs` (`bounds_for_range`): while an input method composes, the box its candidates stand under is at the start of the marked text, whatever part of it is asked for, and a box's end the last layout lacks, or on another line, is its start. Upstream answered from the last frame's layout, which did not have the letter just typed: the caret came out at the line's start and the marked text as a box of negative width, and the panel jumped at every key.

73. `crates/base/src/text_selection.rs` (`TextSelectionRegistration::region`, `with_region`, `region_of`, `endpoint`, `participates`, `text_selection_region`, `TextSelectionRegionMarker`), `element_ext.rs` (`ElementExt::text_selection_region`): regions of the window's selection. A participant takes the region of the marker around it as it registers, and a drag reaches only the participants of the region its anchor is in: carried over another, the cursor goes to the anchor's region's text at the pointer's height. Upstream had one selection over the whole window, and a drag begun in a file's pane and carried over the conversation beside it selected in both. The app marks the conversation and the file's pane (`workbench::SELECT_CONVERSATION`, `SELECT_FILE`). A test (`a_drag_keeps_to_the_region_it_began_in`) holds it.

74. `crates/ui/src/text/edit.rs` (new), `text_view.rs` (`TextView::edit_slot`, `on_unit_click`), `state.rs` (`TextViewState::units`, `is_parsed`, `edit`, `unit_click`), `node.rs` (`BlockNode::render_block`, now over `render_block_plain`; `render_list_item`; `NodeContext::edit`, `unit_click`), `inline.rs` (the mouse-up listener), `mod.rs` (`Span` is public): a document written in where it reads. The view does not edit. It gives a caller the blocks a caret can stand in, by where each is in the text (`EditUnit`: a paragraph, a heading, a block of code, a table, a rule, an empty item of a list, anything else drawn as one piece), hands it a press on one that was no drag (`UnitClick`, with the run of words under the pointer and the byte of it, which the run notes for the block's own press as the button is let go), and draws the caller's element in one block's place or under it (`EditSlot`), a list's mark and a quote's bar kept around it; `warm`, the block is still drawn and the element laid out over it unseen, for a field's first frames. The room under the element is the block's: a heading's, a scroll table's, a paragraph's gap. A block that can be pressed is drawn in a `div` of its own for the press. `crates/base/src/input/base/state.rs` (`caret_rows`): whether the caret is on a field's first row and whether on its last, so a caller carries it on to what stands over or under the field.

75. `crates/ui/src/text/node.rs` (`CodeBlock::render`): a press on a code block's own buttons stops there, so it is no press on the block (74).

76. `crates/ui/src/text/node.rs` (`CodeBlock::indented`, `CodeBlock::render`), `format/markdown.rs` (`Node::Code`): a block of code set by its indent, with no fences, is drawn as its lines are written: their indent kept, in the mono face on a line and a half, with no plate, head or fold, at the size the view's `code_block` style sets where it sets one.

77. `crates/ui/src/text/edit.rs` (`EditSlot::run`, `run_part`; `UnitClick::press`), `node.rs` (`BlockNode::render_top`; the block's press: a `press` on the button going down, then the click, and a text cursor), `document.rs` (`render_root` draws `render_top`): the caller's element in the place of a run of blocks of the top level, and a press a drag may follow (74). Since a markdown file written in as it reads became one editor (`docs/panels.md`), the app gives no view a slot or a press handler, so 74 and 77 draw nothing of their own; they can be taken out with the next update.

78. `crates/ui/src/text/format/markdown.rs` (`times_signs`, `as_written`; `Node::Emphasis`, `Node::Strong`): an emphasis whose opening or closing stars stand between two digits (`16*0.9 … 15*0.9`) is its words with the stars as written, not italic or bold. The composer's editor reads them the same way (`live/markdown.rs`).

79. `crates/base/src/input/base/state.rs` (`line_around_cursor`, `end_of_line`): the line the pairs (38) look at is the caret's line as written, not Home's and End's targets, and End never goes back past the caret. With soft wrap End stops after a row's last word, short of the spaces it broke at, so a caret between two of them had an end before it, and the next letter typed panicked on the slice and quit the app.

80. `crates/base/src/input/base/state.rs` (`previous_boundary`): a `\r` at the text's start is not stepped back past. A file whose first line ends `\r\n` with nothing on it had the step from its start go below zero: Backspace or ← there panicked in a build with overflow checks, and in one without took the whole file into the selection.

81. `crates/ui/src/text/inline.rs` (`request_layout`): inline code is set with no contextual forms or ligatures (`calt`, `clig`, `liga` off). gpui shapes a paragraph whole and wraps it after, so a mono face's `://` broken after the colon kept its slashes' form for after a colon, moved left under it: the next line's `//` stood out past the margin, outside its plate.

82. `crates/ui/src/text/node.rs` (`attr_chip`, `AttrChip`; `render_div`'s chip and a heading's): a chip of Quarto's attributes shows their short form, the id and the classes with "…" for the rest, and a click shows them whole, wrapped, fading in; a click that selects nothing shows the short form again.

83. `crates/ui/src/text/find.rs` (`TextHits`, `TextAt`), `text_view.rs` (`TextView::hits`), `state.rs`, `inline.rs` (`paint`): a view handed a `TextHits` keeps where each run of its words was painted, its layout and its text, so the application can ask which letter is under a point.

84. `crates/base/src/tooltip.rs` (`TooltipOverlay::claim_by`, `held`, `request_hide_from`, `pending`), `crates/ui/src/tooltip.rs` (`managed_tooltip`'s prepaint and its hover's end): a trigger lays a hitbox of its own and claims with it, and the overlay keeps the last one that claimed: the pointer on it keeps the tooltip in a frame that claims nothing. A view the window replays from its cache (the sidebar) lays nothing out, so its triggers never claimed past the frame the pointer came in, and every tooltip in it went before it showed (entry 30's rule); a replay keeps the hitboxes with their ids. A hover's end hides only its own trigger's tooltip, shown or waiting: the pointer carried in one move from a trigger in one view onto one in another is heard entering the second first, and the first one's end hid the new tooltip.
85. `crates/ui/src/text/cells.rs` (new), `node.rs` (`render_scroll_table`'s `table_mark` and `cell_mark`, a table's selected text), `inline.rs` (`layout_selections`), `global_state.rs` (`table_spots`), `state.rs` and `selection_adapter.rs` (`selection_ends`, `multi_click_points`): a table's cells in the selection. A table and each of its cells say where they are painted while their words paint, and a run of text in a cell takes the band between the selection's two points only when both are in its cell; with the ends in two cells every cell of the block between them is whole, and with one end outside the table whole rows are, to the table's edge that way. Upstream takes every letter in the band across the whole width, which in a table selects in the cells beside the one dragged in. An end put at a table's height is kept with the table's scroll (`TableSel`, by the point the selection keeps for it) and moved by as much as the table scrolls after, and a double click's point the same; the end still following the pointer is not moved. Upstream reads both ends where they are in the window, so a sideways scroll moved the selection onto other words. A selection's cells are copied with a tab between them and a row with none of it is left out; upstream joined every cell of every row with spaces. The module's tests are not run from the repository's root (`docs/platform.md`).
86. `crates/base/src/input/base/state.rs` (`scroll_room`): how far the editor's view is scrolled down and how far it can go, from its last layout, for the fade the application draws at the editor's top and foot. The editor keeps its own offset and says neither.

87. `crates/ui/src/text/node.rs` (`table_head_tint`, `table_frame_line`; both table layouts): a table's head row stands on a shade, as the application's own editor draws its tables, and the frame's line is drawn once, over what the frame holds, with the four corners painted in the ground outside its curve (a canvas in a box around the frame; the frame's own border is clear and is room alone). A frame cuts what it holds at its box and inside its line, so the shade, a fade at a cut side and what scrolled under the edge stood square in its round corners.
88. `crates/base/src/scrollbar.rs` (`WIDTH`), `lib.rs` (`SCROLLBAR_WIDTH`): the scroll bar's width is public, so the application's seam drawn over the conversation leaves the bar's strip to it.
89. `crates/ui/src/text/node.rs` (`render_list_item`), `format/markdown.rs` (a test): a list item is its mark and one column of everything it holds, so a block after its first (a block of code, a quote, a table, a picture, a paragraph, a nested list) stands at the item's words whatever the mark's width, as GitHub sets it, with the paragraph gap between blocks and none over a nested list. Upstream set each such block in a fixed `rems(1.)` from the list's edge, short of the words of a numbered item, and drew a paragraph after a nested list as a new row with a second mark. The test holds a fenced block in an item, at four spaces after a blank line and at three under the words, to code with none of the item's or the fence's indent (`test_fenced_code_in_a_list_item_loses_its_indent`; not run from the repository's root, `docs/platform.md`).

90. `crates/ui/src/input/search.rs` (`FindTarget`, `FindState`, `EditorTarget`, `SearchPanel::open`, `shown`, `is_open`), `overlay.rs`, `mod.rs`: the find panel finds in any `FindTarget`, not only the toolkit's editor, and is public, so the application's own editor (the app's rendered editor of a markdown file) has the same card, keys and motion. The toolkit's editor is one target (`EditorTarget`), its record of the find still synced into the panel as before; the count comes from the target. `SearchOptions` is exported. Upstream's panel was private and held the toolkit's editor.

91. `crates/ui/src/highlighter/languages.rs`, `languages/{c,cpp,graphql,proto}/highlights.scm`, `registry.rs` (`lua_matches`): every language with a grammar colors its code. C++ took only its own grammar's query, which extends C's and colors next to nothing alone; it now has both, its own first. In both, C's catch-all `(identifier) @variable`, first in C's file, goes last, since here the first pattern to match a node colors it. Swift, C# and CMake take their crates' queries, Protobuf its crate's file (which the crate does not export), and GraphQL one written here (its crate has none); upstream gave all five an empty query. A query written for Neovim has its `#lua-match?` tests made `#match?` with each Lua pattern as a regex: tree-sitter ignores the first, so CMake's shebang pattern colored every first comment as a keyword. The test is the application's (`panels::highlight_tests`), since this crate's tests do not run from the repository's root.

92. `crates/ui/src/input/search.rs` (`SearchPanel::render`): the panel keeps one animation id from its opening to the end of its close (`search-panel-{opened}`), and its close is drawn off `SearchSession::closed_at`; the replace row's turn is drawn off `replace_turn`'s time on a box with no id; the frames for both are asked for in `render`. Keyed on the way it went, the panel's id changed as it began to close, every element in it had a new one and lost its state, and a chevron turned in the session played its turn again as the panel went (the app's `docs/design.md`, A motion keeps no id). Marked `(Studio addition.)`.

93. `crates/base/src/words.rs`, new, and `pub mod words` in `lib.rs`: what a word is, in one place, with Chinese, Japanese and Thai cut by the Mac's `CFStringTokenizer` and by ICU's dictionary elsewhere (`Cargo.toml` takes `core-foundation-sys` or `icu_segmenter` for it). `text_boundary.rs`, `crates/ui/src/text/selection.rs` and `previous_start_of_word` and `next_end_of_word` in `input/base/state.rs` ask it; what is no word they treat as before. `letter_under` in `state.rs` gives a double click the letter the pointer is on, since the caret's place nearest it may be the next word's start.

94. `crates/base/src/scrollbar.rs` (`Scrollbar::shown`): a bar says in a flag of the app's whether it is drawn, set at each paint, the view drawn again when it changes; off once it has faded. The app's conversation and agent terminal keep the layout's seam off their bar only while the bar shows: over a faded bar's strip, a press does nothing for the bar, and the seam hid there for nothing. Marked `(Studio addition.)`.

95. `crates/base/src/input/base/state.rs` (`history`, `scroll_wheel`), `undo_manager.rs` (`has_redos`): whether the editor has a step to take back or do again, for the Editing Tools' buttons; and a wheel's event handed to the editor from wherever the pointer is, for the window's scroll router.

96. `crates/ui/src/input/textarea.rs`: `Textarea` takes a size (`Sizable`), as `Input` does, for the field a table's cell is written in.

97. `crates/ui/src/highlighter/wasm.rs` (new: `load_wasm_language`, `parser_for`), `mod.rs`, `highlighter.rs` and `input_adapter.rs` (every parser made by `parser_for`), and the `tree-sitter-wasm` feature in `crates/ui/Cargo.toml`: a grammar compiled to WebAssembly is loaded while the app runs and registered like any other, so a product colors a language it does not carry once the language's pack is fetched. A parser of such a language needs a store of the WebAssembly runtime of its own, which `parser_for` gives it; one engine is shared by every store, and the store languages are loaded into is kept for as long as the app runs. Off by default: the feature brings in tree-sitter's WebAssembly runtime (wasmtime). `crates/base/src/input/base/state.rs` (`set_highlighter`): the highlighter is built again at the next frame, so a language registered after an editor of it was made colors it at once; upstream waited for the next change of the text. Marked `(Studio addition.)`.

98. `crates/base/src/input/editor/highlighting.rs` (`InputHighlighter::tree_now`), `crates/ui/src/highlighter/highlighter.rs` (`parsed`, `fresh_tree`) and `input_adapter.rs`: the highlighter says whether its tree was parsed from the text as it is or only moved along with an edit while a parse is still to come, and hands the tree on only in the first case. `crates/base/src/input/base/state.rs` (`NewLine`, `NextLine`, `set_next_line_indent`, `enter`): the rule for a new line's indent is handed the whole text, the caret's offset and that tree as well as the line, so an application reads its language's indent query over it, and answers, where the caret was between an open and its close, the indent of the line the close moves down to; Enter puts the close on a line of its own and the caret on the line between. Marked `(Studio addition.)`.

99. `crates/base/src/input/base/state.rs` (`letter_on`, `letter_under`, `select_for_menu`, `context_menu_capabilities`), `crates/ui/src/input/{mod,input,textarea,editor}.rs` (`FieldMenu`) and `crates/ui/src/text/inline.rs`: a right click selects the word under it in every field, by the letter the pointer is on, so the right half of a word's last letter is that word and not the space after it, and a click off the words puts the caret there; a field that hides its letters selects nothing and offers no Copy. The menu itself is the application's: a field with no answer of its own (`on_secondary_click`) hands the click to `FieldMenu`, and the system's menu and the builder for one (`context_menu`) are gone from the fields. In a text view a right click on a space selects nothing.

100. `crates/ui/src/text/find.rs` (`TextWaves`), `text_view.rs` (`TextView::waves`), `state.rs`, `inline.rs`, `mod.rs`: words with a wavy line under them in a text view, each in its ink, wherever they stand whole and are not code: the marks of a check of the writing in a paragraph the rendered editor hands to a text view (one with a formula in it, a callout). Marked `(Studio addition.)`.

101. `crates/ui/src/text/blocks.rs` (new: `Blocks`, `Stood`, `Kept`), `document.rs`, `state.rs`, `node.rs`, `find.rs`, `mod.rs`: a document of sixty blocks or more is laid out whole once, and after that only the blocks in the pane and half its height either way are made, each where it stood, until the text, the look or the width is another. The find's count and the ends of a selection take in the blocks left out; a table's side scroll is kept in `NodeContext`; a block that changes height on its own (`lively`) is always made. `window_selection.rs` has the test, `a_long_document_is_selected_past_what_is_made`.

102. `crates/ui/src/text/state.rs` and `document.rs`: the document drawn is an `Arc` the view and the background parser share, and the parser starts from the one already parsed (`ParseMode::BaselineAck`), where it read the whole text a second time.

103. `crates/base/src/input/editor/display_map/text_wrapper.rs` and `crates/base/src/input/base/element.rs` (`MANY_ROWS`, `rows_near`): of a line that wraps to very many rows, those in sight and those near the caret and the selection's ends are shaped, and the rest are their places alone.

104. `crates/base/src/input/editor/display_map/text_wrapper.rs` (`rewrap`, `put_lines`): a change inside a line of 256 rows or more wraps it from the row before the change until its rows are the old ones again, through gpui's `wrap_line_after`, where a file of one line was wrapped whole at every key. `test_long_line_is_rewrapped_where_it_changed` holds the two alike.

105. `crates/base/src/input/base/element.rs`: over the margin of the line numbers the pointer is an arrow, where it had the I-beam of the words.

106. `crates/ui/src/notification.rs`: the clock that moves notifications along (`NotificationList::tick`) runs only from a push until the last notification is gone. Upstream spawned it in `NotificationList::new`, which `Root` calls for every window, and ticked every 50 ms for the window's life, waking the main thread twenty times a second in a window that never showed a notification.

107. `crates/base/src/scrollbar.rs`: the bar and its thumb light, and take a press, only while the bar's own hitbox is hovered: the listeners are the window's, and a card or a menu over a scroller lit the bar under it. The frame after a scroll's last step is asked for with `request_animation_frame`, since a view's notify is dropped while gpui draws, and the bar never began to fade where nothing else drew.

108. `crates/ui/src/tooltip.rs` (`render_tooltip`, `lifted`, `Tooltip::render`) and `crates/base/src/tooltip.rs` (`TooltipTransition::Leave`, `TooltipOverlay::let_go`, `LEAVE_DURATION`): a tooltip's shadow is laid under its card by the renderer, and on the way in the card is solid before the shadow comes; it goes by fading where it stood over 120 ms, its shadow first, where upstream's went from one frame to the next. gpui adds up the alpha of what it lays on something half clear, so in a window that lets what is under it through, a card half there over its own shadow came out darker than the page. Marked `(Studio addition.)`.

109. `crates/ui/src/scroll/side.rs` (new), `scroll/mod.rs`, `scroll/scrollable_mask.rs` (`ScrollableMask::paint`), `crates/ui/src/text/node.rs` (`math-room`, `side_fade`, `render_callout`): what goes sideways inside a page tells the application so as it is painted (`name_side`, `name_side_handle`), and an application that routes the wheel asks which is under the pointer (`side_under`). A display formula is as wide as it is, where it was stretched to its room and had nothing to scroll, and fades at a side that is cut as a table does; in a callout the fade is into the callout's ground.

110. `crates/ui/src/text/markdown_ext.rs` (`reads_math`), `format/markdown.rs` (`push_math`): math is read wherever there is a face to set it in, and not only with Quarto's syntax on.

111. `crates/ui/src/input/search.rs` (`show_with_focus`): the find opened with its replace row gives the keyboard to the words to find while there are none, where it gave it to the replacement.

112. `crates/ui/src/text/format/markdown.rs` (`parse_paragraph`, `take_alert`, `Node::Table`), `format/html.rs`, `node.rs` (`BlockNode::List::start`, `BlockNode::Blockquote::alert`, `Alert`, `render_list_item`): a line ended with two spaces or a backslash ends there, where the break was dropped and two words became one; a table's row has its head's cells, short ones filled and long ones cut; a list begins at its own number; a list under a task has its marks; a GitHub alert (`> [!NOTE]`) is drawn as one. A Quarto fence right under a table's last row closes its div (`blocks_of`), where it was drawn as a row.

113. `crates/ui/src/text/inline_flow.rs` (`image_size`, `intrinsic_image_size`), `node.rs` (`ImageNode::words`, `picture_words`): a picture that shares its paragraph is as large as it is, no wider than the words' room, where upstream drew it three quarters of a line high; a share given as its width is of that room. One that cannot be drawn leaves its alt text, or its file's name.

114. `crates/ui/src/text/find.rs` (`TextFind::painted`, `take_aside`, `KeptViews::select_all`), `cells.rs` (`table_mark`): a view says when it has looked for the words asked for, so that none found is an answer; a match past the side of a wide table is brought into its view; the views a caller keeps are selected whole together.

115. `crates/ui/src/text/inline.rs` (`row_left`, `Spots::at`, `layout_selections`, `paint_range`, `paint_selection`) and `crates/base/src/text_selection.rs` (`letter_box`, `selection_range_for_run`): a selection and a found word stand where the text does when it is set to the middle or the right, and where it is written from right to left (gpui's 14 and 15).

116. `crates/base/src/input/base/element.rs`: a field that does not wrap and is
    no code editor has no bar along its foot, which stood over its one line of
    words (a table's cell being written in).

120. `crates/base/src/input/base/rope_ext.rs` (`clip_caret`, `line_words_end`), `state.rs` (`end_of_line`, `line_break`, `with_line_breaks`, `select_to`, `on_chars`), `movement.rs` (`move_to`) and `selection.rs`: a line break written `\r\n` is one: no caret stands inside it, End, Backspace and Delete go by it, and Enter and a paste write the break the line has. Upstream put the caret at a line's end between the two, and a letter typed there parted them.

121. `crates/base/src/input/base/rope_ext.rs` (`cluster_before`, `cluster_after`) and `state.rs` (`previous_boundary`, `next_boundary`): the arrow keys, Backspace and Delete go by what a reader takes for one character. Upstream went by code points, and an emoji of several was taken apart.

122. `crates/base/src/input/base/undo_manager.rs` (`PAUSE`, `is_adjacent`) and `state.rs` (`end_undo_step`, `carry_edit`): typing is a step of undo a word, ended too by a pause of a second and by the application (a save). Upstream joined all that was typed on a line. `carry_edit` makes a change from another view of the same text a step as typing here would.

123. `crates/base/src/input/editor/indent.rs` (`shift_lines`): the lines of a selection are moved in or out in one edit, one step of undo, with nothing put on an empty line nor on one the selection only reaches the start of. Upstream made an edit a line and left spaces on the empty ones.

124. `crates/base/src/input/base/state.rs` (`taken`, `put_taken`, `cut`, `copy`, `paste`): in a code editor Cut and Copy with nothing selected take the caret's line, and Paste puts such a line over the caret's.

125. `crates/base/src/input/editor/search.rs` (`update_matches`): with whole words, a match between characters of a script with no spaces counts, since nothing there says where a word ends.

126. `crates/ui/src/text/node.rs` (`BlockNode::ListItem::number`, `render_list_item_row`, `list_selected_source`), `format/markdown.rs` (`written_number`): an item of a numbered list shows the number it is written with, at every depth. Upstream counted from the first item's, and in letters below the first list, so `1. 2. 1.` read as 1, 2, 3.

127. `crates/base/src/input/base/element.rs` (`layout_cursor`), `blink_cursor.rs` (`CARET`): the caret is as tall as the letters it stands among, 1.2 of their size. Upstream's was 0.85 of the line, taller wherever lines stand further apart. `state.rs` (`composing_range`): where the text an input method is composing stands.

128. `crates/base/src/element_ext.rs` (`on_prepaint`): the box that measures is put at its parent's corner. Upstream left its place to the layout, which in a box that is no flex row is under the last child: a tooltip's trigger was measured a whole height too low, the pointer was not in it, and the tooltip went as soon as it had come.

129. `crates/base/src/input/base/blink_cursor.rs` (`turn`, `painted_in`), `element.rs`, `state.rs` (`show_cursor`): a turn of a field's caret paints the caret again alone (`Window::paint_live`, gpui's 16), and behind another app's window its clock stops. Upstream had the window laid out and painted whole twice a second for as long as a field had the keyboard.

130. `crates/base/src/input/editor/search.rs` (`SearchSession::open`): a find asked for again while it is open is not counted as another opening. ⌘F with its panel open and the keyboard back in the text gave the panel a new id, so it went and came in again. Marked `(Studio.)`.

131. `crates/base/src/input/base/element.rs` (`mark_click`), `crates/ui/src/input/search.rs` (`SearchPanel::is_replacing`): a press on a mark in the margin is heard only where the margin is what the pointer is over. Heard under the card the mark had opened, a second press opened the card anew and never shut it, and a press on any menu over a mark opened the mark's change. The find says whether its replace row is out, for a button that puts it out and away. Marked `(Studio.)`.

132. `crates/ui/src/input/search.rs` (`SearchPanel`), `locales/ui.yml` (`Find`): the find's words, its tooltips and what it says of the matches are in the window's language, in the studio's eight. They were written in English in the source, and stood in English in every language. Marked `(Studio.)` where the placeholders are set.

## Its tests

The whole suite runs in a copy, since this folder is a workspace of its own whose lock is upstream's: copy `vendor/` elsewhere, put the product's `Cargo.lock` and upstream's `themes/` (from the cargo checkout of the revision above) in the copy of this folder, add `[patch."https://github.com/zed-industries/zed"]` with `gpui = { path = "../gpui/crates/gpui" }` and `gpui_macos = { path = "../gpui/crates/gpui_macos" }` to its `Cargo.toml` (and `gpui_apple` the same way, where a product has its own), and run `cargo test --workspace --lib`. Four tests say what this copy does where upstream does otherwise: the room after the line numbers, the find's panel drawn until its close has played, and two of undo, which takes a word at a time.

## Updating

Check out the new upstream revision, copy the four crates over these, re-apply
the changes listed above, update the revision here, and build.

133. Every crate: fitted to gpui 0.3.0 from crates.io (an element is `IntoElement` by itself, `PathBuilder`, `Modifiers::secondary(cx)`, `open_window_sync`, `ScrollEvent`). Upstream's 1.1.0 is on it too, and is taken a part at a time.

134. `crates/ui/src/input/input.rs` (`ground`): a field is a soft ground with no line round it. Upstream's outline stood in bars and cards that have one.

135. `crates/ui/src/text/inline.rs` (`link_spot`, `range_boxes`), `node.rs` (`link_said`): a link in a text says its address while the pointer rests on it, through the managed tooltip.

136. `crates/base/src/tooltip.rs` (`keep_tooltips_in`), `crates/ui/src/tooltip.rs` (`hide_tooltips`), from Toki: a window drawn as a card inside clear room keeps its tooltips in the card, and an app puts away the tooltip showing as a list opens over its trigger.

137. `crates/ui/src/text/style.rs` (`TextViewStyle::lang_marks`), `node.rs` (`chunk_icon`, `chunk_label`), from Onyx: a plain fenced block with a language has the head a chunk has, its language's mark and name at the right, with no fold.

138. `crates/ui/src/input/input.rs`, `textarea.rs` (`flush`), from Onyx: no room round a multi-line field's text, for one that stands in line with the text around it.

139. `crates/base/src/input/base/state.rs` (`SplitRuns`, `set_split_runs`), `element.rs` (`layout_lines`), from Onyx: a function cuts each line's runs again before it is shaped, one script in one face and another in another.

140. For a touch keyboard, from Onyx: `crates/base/src/input/base/state.rs` (`text_length_utf16`, without which a field had a caret and no keyboard; `text_input_configuration` and `plain`, its corrections, capitals and suggestions; a line break typed where Enter submits is Enter), and `crates/ui/src/tooltip.rs`: no tooltip comes after a touch.

141. `crates/base/src/input/editor/search.rs` (`jump`, `show_match`, `SearchSession::on`): a match comes into view as its words are typed and at each step, and stands in the upper part of the view, by the figures of the file crate's `sight.rs`, written here once more. A find opened on the words it had goes nowhere until they change or a step is asked for, and closed then selects nothing. It takes the selection's words where they are on one line, begins again at the first match past the last, and after a replace goes to the match after what was put in. Upstream left the first match out of sight and brought the others to the view's edge.

142. `crates/base/src/input/base/movement.rs` (`page`, `display_row`), `state.rs` (`SelectPageUp`, `SelectPageDown`): a page down or up moves the view and the caret by as much, and with ⇧ selects. Upstream moved the caret alone, and had no such keys with ⇧.

143. `crates/base/src/input/base/state.rs` (`hold_under`, `set_input_bounds`), `element.rs`: in a code editor the text stays where it is as a card comes out over it, and the first line in view stays the first as another width wraps the lines anew.

144. `crates/base/src/input/base/element.rs` (`paint`): the selection and a find's matches are painted behind another app's window too. Marked `(Studio change.)`.

145. `crates/base/src/input/editor/pairs.rs` (`typed`): the third of three quotes is closed by nothing. One more was left under the words.
146. The inline completion, made fit to write with: `crates/base/src/input/base/ghost.rs` (`Ghost`, `next_word`), `element.rs` (`layout_inline_completion`, the line's painting), `editor/display_map/text_wrapper.rs` (`LineLayout::ghost_rows`), `editor/lsp/completions.rs`, `kind.rs`, `movement.rs`, `state.rs`. Upstream painted its first line over the words after the caret, at the top row of a wrapped line, never wrapped it, and left a selection, a find's wash and the folds under it where they had been. It is laid out with the line now: it wraps, the words after the caret go to its end, and all that is under it goes by one height. Letters typed that it begins with go into it; it is asked for after a letter and a new line, never after an erasure, with a selection, while an input method composes or in a text that cannot be written in; it is kept for the place it was made for, taken only while it is drawn, whole or by the word (`TakeNextWord`, ⌘→), as one step of undo, and is gone after any other change to the text. Marked `(Studio addition.)` or `(Studio change.)`.

147. `crates/base/src/input/editor/search.rs` (`set_search_apart`, `SearchSession::apart`), `crates/ui/src/input/overlay.rs`: an application that draws the find's card itself opens the search session with no panel drawn, and the find's keys go on to its window. A find opened on what is selected stands on it, so the first step goes to the next.

148. `crates/base/src/input/base/element.rs` (`paint`): a find's matches are yellow and the one it stands on orange, with no selection's color over it, as `file-view`'s `sight.rs` has them in every other kind of file. Marked `(Studio change.)`.
