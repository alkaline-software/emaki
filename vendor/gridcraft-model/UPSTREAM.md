# gridcraft-model

What a workbook is, copied from GridCraft (https://github.com/storytold/gridcraft, `crates/model`, MIT or Apache-2.0) at `b3acae6b7782ea236d0fb87a0121fd1ba2e14c2b`. The root `Cargo.toml` `[patch]`es that repository with this copy.

## Changes

Each is marked `(Studio addition.)` or `(Studio change.)` where it is made. All of them are room for what a file of Excel's says and upstream's model had no place for; the reading and the writing are in `gridcraft-xlsx`.

1. **Cells and styles**: a font by the theme's part it follows, what else a style says, a formula written plain.
2. **Filters** by a moving date (`FilterCriterion::Dynamic`) and by days, months and years (`Dates`).
3. **PivotTables, printing and protection**: every field a card here sets (groups, looks, rules of labels and figures, page order, first page, what errors print as, what is allowed under protection).
4. **Slicers and timelines**: their look, the reports they are for, the span of time chosen.
5. **What-if** (`whatif.rs`): the scenarios and the data tables of a sheet.
6. **Objects**: a picture's crop, turn, light, color, clearness and line (`PictureLook`), a shape's outline by the file's name for it, its turn, dashes and members (`ShapeFormat`, `Grouped`), the order they lie in (`Sheet::order`), and their names and whether they are hidden (`Sheet::tags`).
7. **Charts**: lines and areas whose parts make a whole, radars filled and with markers, scattered points with lines and markers, and Pareto.
8. `Cargo.toml` names the other crates by the repository and its revision.
9. **Form controls** (`Control`, `controls.rs`) and the groups that have one in them (`Tie`), a window parted in panes (`Split`), the rulers of Page Layout, and what a chart and a series are beyond their kind (`ChartMore`, `SeriesMore`); four kinds of surface; how a chart in three dimensions is seen (`ChartEye`, `Chart::eye`).
10. **How a chart in three dimensions may be seen** (`Chart::see`) and what its columns are (`ColumnShape`).

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's. Then test it in a copy outside this repository that is its own workspace, with the changed crates beside it: `RUST_MIN_STACK=33554432 cargo test -p gridcraft-engine -p gridcraft-xlsx -p gridcraft-chart -p gridcraft-model`.
