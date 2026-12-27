# gridcraft-engine

What is done to a workbook, copied from GridCraft (https://github.com/storytold/gridcraft, `crates/engine`, MIT or Apache-2.0) at `b3acae6b7782ea236d0fb87a0121fd1ba2e14c2b`. The root `Cargo.toml` `[patch]`es that repository with this copy.

## Changes

Each is marked `(Studio addition.)` or `(Studio change.)` where it is made.

1. **Slicers and timelines** (`cmd/slicer.rs`): put in for a table or a report, pressed, cleared, sized, taken out.
2. **Subtotals, outlines, text to columns** (`cmd/data.rs`, `outline.rs`): the eleven functions, replaced or taken out, totals above or below, a page for each group; formats for each column that is cut; an outline worked out from the formulas.
3. **What-if** (`cmd/whatif.rs`): scenarios are kept on their sheet, and a data table goes on being worked out, as the file has it.
4. **A formula worked out a step at a time, as Excel's Evaluate Formula does, into the cells it names and out of them again, and what is doubtful in a sheet** (`steps.rs`).
5. **PivotTables** (`pivot.rs`, `cmd/pivot.rs`): a report's style is drawn over its cells (`dress`) and never written in them; rules of labels, of figures and of the first so many; the records behind a figure; a sheet for each page.
6. **Printing** (`cmd/print.rs`): the first page's number, the order of the pages, black and white, draft, comments, errors.
7. **Data from a file** (`cmd/getdata.rs`): a text comes in with the connection Excel reads it by, and Refresh All reads it again; a workbook's sheets come in as they are. The same file has the picture behind a sheet, the views a person named and Always Open Read-Only.
8. **Charts** (`cmd/insert.rs`): the kinds added to the model; a combined chart begins with its last series as a line, as Excel's does; one there are too few series for is refused.
9. `Cargo.toml` names the other crates by the repository and its revision.
10. **`control.make`, `control.format` and `control.set`** (`cmd/controls.rs`) make a form control, set it and press it: its cell has what it says. `object.move` and `object.delete` take one too, and a copied sheet has its own. What a sheet prints reaches as far as its slicers and its controls (`cmd/print.rs`), which were left off the page where no cell stood beyond them. Slicers and controls go with the rows and columns put in or taken out, which slicers did not.
11. **`view.split` and `view.ruler`** say so in the sheet; upstream's froze the panes, and kept the ruler as an option of the program.
12. **Kinds of chart in three dimensions**, surfaces and a pie with a second beside it (`chart_more`).
13. **A font as a command leaves it** (`dressed` in `cmd/format.rs`), for letters inside a cell, and `chart.set` with `eye` and `shape`. An `.ods` is opened with the functions there are (`io.rs`).

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's. Then test it in a copy outside this repository that is its own workspace, with the changed crates beside it: `RUST_MIN_STACK=33554432 cargo test -p gridcraft-engine -p gridcraft-xlsx -p gridcraft-chart -p gridcraft-model`.
