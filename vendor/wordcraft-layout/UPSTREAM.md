# wordcraft-layout

The crate that sets a document's lines and pages, copied from WordCraft (https://github.com/storytold/wordcraft, `crates/layout`, MIT or Apache-2.0) at `325e5a6157930d076816f41425d89fa37022cdf3`. The root `Cargo.toml` `[patch]`es that repository with this copy; `vendor` has four more of WordCraft's crates, and the rest are the repository's own, at the same revision.

## Changes

Each is marked `(Studio addition.)` where it is made.

1. **A page break at a paragraph's end leaves no line on the next page** (`para.rs`, `lib.rs`): upstream set the paragraph's mark there, and everything after it stood one line low. The room after the paragraph goes with it, and the caret has a place after the break.
2. **Closing marks hang past the line's end** (`hanging` in `para.rs`) where the lines are set to both margins: a comma or a full stop whose word fits stays with it, as Word has it.
3. **A line of a picture alone ends at its foot** (`para.rs`): upstream left the font's descent under it.
4. **A justified line is squeezed and stretched as Word's** (`break_lines`, `shrink_line_spaces`, `stretch_line`): spaces give up at most a quarter, and only where the line would otherwise be stretched twice as far.
5. **East Asian text** (`line_metrics`, `auto_space`, `snap_chars`): a face's line is three tenths taller, half above and half below; a letter or a figure beside a Chinese one has room between them; a grid of characters adds the same to every character; quotes break where Word breaks them.
6. **A grid of lines** (`Grid`): spacing above single is counted against the text's height.
7. **What a line's spacing leaves under it may go past the page's end** (`Line::under`), and three lines of which two fit go over whole.
8. **The room between paragraphs is the larger of the two** unless the document adds them up; a space Word chooses is 14pt (`space_between`, `AUTO_SPACE`).
9. **Borders round a paragraph take room**, and like neighbors share one box (`boxed`).
10. **An empty paragraph that ends a section has no line** (`ends_section_only`).
11. **Tables** (`table.rs`): columns with no widths share out the table's own by what is in them; a row cut by the page's end keeps its text's distance from the border; a row of an exact height shows only what it holds.
12. **Equations** (`math.rs`): Word's shapes of big operators and brackets, the size of a fraction in a fraction, the height of a superscript and the leading over an equation on its own line.
13. **An exact line's baseline** is four fifths down, whatever the face.
14. **Shading and highlight are as tall as the letters** (`Line::text`, `display.rs`): what a line's spacing or a grid adds stays white, except on an exact line. Runs of one color that touch are one plate. The caret (`caret_metrics`) is as tall as the letter before it.
15. **Underlines and lines through** (`strokes.rs`) are where the face says, and each of Word's kinds has its own strands and dashes.
16. **Borders** (`borders.rs`): every style's strands, gaps, dashes and shades, for paragraphs, letters, pages and cells. `frame` closes a line of several strands round its box; between two rows or cells the wider line is drawn (`wider`), and a line between rows takes its room in the lower one. Straight lines are filled boxes, since the renderer rounds the ends of a stroke.
17. **A paragraph's shading** reaches 4/3 pt past its text, goes out to its borders, and covers the space between two paragraphs that share it.
18. **Footnotes**: a line fits over the notes only with its whole height and the space after its paragraph; a note is cut with two lines at least on each side; the line over the notes is .75 pt, where a line through its text would be.
19. **A row cut by the page's end is closed under its last line.**
20. **Lines between columns** (`column_lines`) go from the section's top to the end of its longest column. A picture in an exact line is cut to it.
21. **Pages may be numbered from 0**, and the half em beside a page's number is there only with the compatibility switch `balanceSingleByteDoubleByteWidth` (`beside_page_numbers`).
22. **A character its East Asian face lacks** is set in Microsoft YaHei, and hangul in Batang (`lent_han`, `lent_hangul` in `para.rs`), where the caller has loaded them.
23. **A border round letters makes its line taller** (`letter_edges`), but where the bordered words begin with a space.
24. **A grid of characters leaves room after a justified line's last character** (`grid_room`), which is not counted when the line is fitted.
25. **With `doNotUseHTMLParagraphAutoSpacing`** a space Word chooses is 5pt, and spaces add up.
26. **Waves and slanted dashes** (`borders.rs`) are Word's own tiles, laid from the top corners for the sides and the bottom corners for the foot; which dash of a row comes first goes by the line's width.
27. **What a key costs** (`next_first_lines`, `place_objects`): the look at the next paragraph, for one kept with it, is remembered as any paragraph's layout is, and a paragraph with no object in it is not gone through for one. The lookaheads were nine tenths of laying a document out again after a key.
28. **Up and Down pass over nothing** (`vertical` and `next_line` in `hit.rs`): the next line in the document's order, across a table's rows the cell the caret's column is in, and a column's foot goes on at the next one's head. Upstream took the nearest line whose own extent held the caret's column, so a list or a quote was skipped whole.
29. **What a heading is kept with** (`next_first_lines`): as many lines of the next paragraph as may stand alone at a page's foot, and the paragraph after that where the next one is kept with it. Upstream asked for one line, and a heading was left at the foot with its two-line paragraph on the next page.
30. **An even page with no header of its own has an empty one** (`headers_footers`), where the document has two kinds: upstream showed the odd pages'.
31. `Cargo.toml` names the other crates by the repository and its revision, where upstream's names them by their place in the workspace.
32. **A missing East Asian face** (`line_as_named`, `primary_ea`): what stands in for it is used where it is of its kind, and its line is as tall as Word makes the line of the one named.
33. **A cell over several columns asks for its width of them together** (`autofit`, `ColumnContent` in `table.rs`): upstream shared what it needs out evenly and held every column to its part, so a border between two of them that a hand had moved went back. `measure_table_content` gives what each column needs apart from what such a cell does, for the pane to know how far a border can go.
34. **A long sheet is laid out in strips** (`strips.rs`), so Web Layout, Outline and Draft draw what is in view.
35. **Floating drawings lie as high as they are said to** (`layers.rs`, `Placed::Layer`), a hidden one is not laid out.
36. **A watermark's letters fill its box** by their ink (`Warp::whole` in `wordart.rs`), turned with it.
37. **Every outline is drawn** (`preset_draws` in `display.rs`), by `deckcraft-geom`, which has them all: this crate depends on it. A shape's words stand in the part of it the standard gives them, with the box's own room round them (`insets` in `textbox.rs`).
38. **Words turn with the shape they are in** (`turned_boxes` in `display.rs`, `Page::turns`), in a group too, and are never mirrored; a box that says so has them upright.
39. **Ink can be left out of the page** (`DisplayOptions::ink_apart`), for a window that draws it itself, and an ink's picture goes past its frame as far as its strokes do.
40. **A fill seen through** in a diagram is painted as WordArt's are (`Draw::Art`).
41. **A section's last page is closed by its own section** (`closed`): its notes stood by the next section's margins, and its text by the next one's alignment.
42. **A text frame stands where it says** (`frame_box`, `place`, `stand_frame`, `Placed::Frame`), in the body, a header and a footer, and the text goes round it: what is after it, and what is before it on the page, laid out again with the frame known (`known`, at most `MAX_OVER_PASSES`). One that runs past the page goes on with its text, one taller than the page is pushed up to its edge. A height that is exact cuts what is over it (`cut`), and the box of the last paragraph goes to the frame's foot (`Boxed::fill`).
43. **A frame at the head of a row's first cell** carries the row (`place_rows`), and counts for nothing elsewhere in a table; a table in the text stands in the first room beside a frame that takes it whole, else under it (`beside_frames`).
44. **No word is broken to fill a gap beside an object** (`cut_word` in `para.rs`): the line goes to the next room that takes it.
45. **A paragraph that goes on to another page or column is broken anew** round what stands there (`around` in `place_para`).
46. **A drop cap stands on its line's own height** (`Cap`, `ParaLayout::cap`): what of it is taller than its paragraph is gone round by the next.
47. **A cell cuts a paragraph's box at its sides** (`in_cell`), whose own borders are what is seen there.
48. **Simple Markup** (`DisplayOptions::simple`, `SIMPLE_BAR`, `changed_lines` in `display.rs`): with the markup off, a red bar beside each line with a change, those that only lost words among them; comments keep their shade. Where the bars are is asked for by a press on one.
49. **A graphic's words fall back** (`display::caption_runs`): a letter its face lacks is drawn in the face the body's words fall back to, where upstream drew an empty box, as in a chart titled in Chinese.
50. **East Asian letters beside a Latin face** are in SimSun, and Korean in Batang (`lent` in `para.rs`, `wordcraft_fonts::word::lent`), as tall as Word makes them.

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio addition" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's. Then `cargo test --lib` in this folder: `tests.rs` and `tests_grid.rs` have tests for most of these, marked too. All of it was measured on Word 16.118's own PDFs of documents made for it. The page a long document's chapters begin on, beside Word's, is the check that counts.
