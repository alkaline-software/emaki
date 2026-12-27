# gridcraft-chart

The crate that draws a chart, copied from GridCraft (https://github.com/storytold/gridcraft, `crates/chart`, MIT or Apache-2.0) at `b3acae6b7782ea236d0fb87a0121fd1ba2e14c2b`. The root `Cargo.toml` `[patch]`es that repository with this copy.

## Changes

Each is marked `(Studio addition.)` or `(Studio change.)` where it is made.

1. **`Ways` in `ChartData`**: what a deck's chart says and a workbook's model does not (each point's color, the gaps, an axis's ends, a doughnut's hole, whether a radar is filled).
2. **A doughnut has a ring for each series**, the first inside.
3. **A pie's parts are in the workbook's own colors**, where upstream took the default theme's.
4. **Lines and areas whose parts make a whole, a radar's markers, scattered points with lines alone, and Pareto** (`render.rs`).
5. **A histogram's bins are as wide as Excel's** (Scott's rule), and the closing price of a stock stands across its line.
6. `Cargo.toml` names the other crates by the repository and its revision, where upstream's names them by their place in the workspace.
7. **Three dimensions, surfaces and pies with a second beside them** (`stand.rs`: the box seen as the file has it seen, its walls, and the columns, bars, lines and areas in it; `deep.rs`; `pies`), points with colors of their own, parts drawn out, and labels that say what the chart asks (`said`).
8. **Axis titles stand by their axes** (`lies`, `axis_titles`): where the bars lie, the categories' title is up the side and the values' along the foot, as in Office.
9. **Columns that are cylinders, cones and pyramids** (`solid` in `stand.rs`): the sides turned to the eye, shaded round, and the head of one that is cut.

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's. Then test it in a copy outside this repository that is its own workspace, with the changed crates beside it patched in: `cargo test --config <a file of the [patch] lines>`. A debug build needs `RUST_MIN_STACK=33554432` for `union_series_references`, upstream's own test.
