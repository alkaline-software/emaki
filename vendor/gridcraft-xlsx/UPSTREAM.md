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
9. **The columns of an `.ods` have the widths and the hiding its file gives them** (`ods.rs`), and formulas that are read as what they came to are told of by a warning of their own (`FIXED_FORMULAS`).
10. **What nobody changed in a package is written back** (`whole.rs`): the theme to the byte while it says what the model holds, and with what was changed put into it otherwise; the runs of comments; what the workbook, a sheet, a table and the properties say beside what is modeled.
11. **A changed object keeps what was not changed** (`patch.rs`, `groups.rs`): a crop, a turn, a color or a name goes into the object's own XML, a group is made and taken apart there, and a chart's title, legend, labels, lines and colors are put into its file (`patched` in `chart.rs`). A chart whose kind or figures change is written anew.
12. **Slicers and timelines** (`slicers.rs`), and reports that share a cache (`pivot.rs`).
13. **Asides** (`asides.rs`): the picture behind a sheet, the views a person named, the file a text was read from, Always Open Read-Only. Excel mends a connection that does not say its columns (`textFields`).
14. **A combined chart has a group for each kind on each axis**, a stock chart has its up and down bars, and Pareto is written as Excel's own (`chartex.rs`).
15. **A window split in panes that are not frozen stays split.**
16. `Cargo.toml` names the other crates by the repository and its revision, where upstream's names them by their place in the workspace.
17. **Form controls** (`controls.rs`) are read from the list a sheet keeps of them, their parts and the old drawing's words, and what changed of one is written into all three; how each is drawn (an `mc:AlternateContent` with an empty fallback) is kept under `control:<number>`, where it was lost. One made here is written as Excel for Mac writes a new one, and one deleted leaves none of its pieces. A control Excel 2007 left in the old drawing alone is read from there and written as the others. A group with a control in it is read as what it is of, tied together (`groups.rs`: `parted`, `tied`). The style every cell begins with keeps the name another language's Excel gives it, where it was written twice (`styles.rs`).
18. **A window parted in panes** is in the model (`Sheet::split`) and written from it, in place of the file's own words (15), and so is whether Page Layout has its rulers.
19. **A diagram may name no layout, style or colors** (`defined` in `kept.rs`): those ids are written `rIdOwn-lo` and the like, of nothing, and Excel draws it by its own.
20. **Charts**: which axes a series is on goes by the first axis there is; points with colors of their own, parts of a pie drawn out and what labels say are read and written (`ChartMore`, `SeriesMore`); three dimensions, a pie with a second beside it and surfaces are read as such and made; how one in three dimensions is seen (`ChartEye`) and whether its columns stand one behind another are read and written.
21. **The runs of a cell's words** are given out for the drawing (`runs`) and kept when the words are written over (`reworded`), and a kept group can be made one the model knows (`groups::adopt`).
22. **What a formula spills is written as its own words** (`t="str"`): as a shared string Excel showed it as `#VALUE!` in a sheet that opens in Page Layout.

23. **The looks letters were given while their cell was written in** go into it (`lettered` in `kept.rs`), each run as Excel writes one, and those nobody changed as they were.
24. **The formulas and names of an `.ods`** (`openformula.rs`, `formulas` in `ods.rs`): upstream read a formula as what it came to. `read_ods_knowing` is told which functions there are, and leaves a formula with another as its value. A cell's attributes are read in one walk (`attrs`), where upstream walked them for each it asks for.
25. **What columns in three dimensions are** (`c:shape`, a chart's and a series'), and a chart turned by a hand, which is put into its own file (`patched` in `chart.rs`).

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's. Then test it in a copy outside this repository that is its own workspace, with the changed crates beside it patched in: `cargo test --config <a file of the [patch] lines>`. Then open what it wrote in Excel: `SEKAI_MADE=<folder> cargo test -p sekai-app` leaves a file for every tool.
