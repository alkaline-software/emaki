# gridcraft-xlsx

The crate that reads and writes a workbook's file, copied from GridCraft (https://github.com/storytold/gridcraft, `crates/xlsx`, MIT or Apache-2.0) at `b3acae6b7782ea236d0fb87a0121fd1ba2e14c2b`. The root `Cargo.toml` `[patch]`es that repository with this copy.

## Changes

Each is marked `(Studio addition.)` or `(Studio change.)` where it is made.

1. **A chart nobody changed is written as it was** (`chart.rs`), with its cells' new places where rows moved; the model holds only a part of what Excel can say of one.
2. **A new chart is in the theme's colors and Excel's grays**, where upstream's fell back on a style of 2007.
3. **A shape's own style is read** (`drawing.rs`), so its color and its white words come through, and its words are in its middle.
4. **Number formats are tidied as they are written** (`styles.rs`): one letter out of place and Excel calls the file damaged.
5. **Checkboxes** (`feature_bags.rs`) are written in the form Excel reads.
6. **The line round a bar or a pie's part is not its color** (`read_series`): most pies have white edges, and the first part came out white.
7. **What the model does not say is written back** (`kept.rs`, called from `drawing.rs`, `chart.rs`, `read.rs`, `sheet_read.rs`, `sheet_write.rs` and `write.rs`): an object nobody changed as its file has it, objects with no place in the model (groups, diagrams, linked pictures), a chart's own files, a sheet that is a chart (read as one with the chart on it and no cells), the 2010 looks of rules and sparklines, shared strings of several looks. An object with no place in the model is a `ShapeKind::Icon` with no words, so the engine moves it with the others. For the engine's caller: `restyle` gives the runs of such strings the font their cell was given, and `copy_to` gives a copied sheet what the first keeps. `passthrough.rs` lets a drawing bring its charts (`KeptReader::within`).
8. **A warning of something a save would leave out begins with `LOST`** (`ReadReport::lost`), for the reader's caller to tell it from the others.
9. **The columns of an `.ods` have the widths and the hiding its file gives them** (`ods.rs`), and its formulas, which are read as what they came to, are told of by a warning of their own (`FIXED_FORMULAS`).
10. `Cargo.toml` names the other crates by the repository and its revision, where upstream's names them by their place in the workspace.

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's. Then test it in a copy outside this repository that is its own workspace, with the changed crates beside it patched in: `cargo test --config <a file of the [patch] lines>`. Then open what it wrote in Excel: `SEKAI_MADE=<folder> cargo test -p sekai-app` leaves a file for every tool.
