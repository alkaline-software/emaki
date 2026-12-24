# gridcraft-numfmt

The crate that writes a number in a cell's format, copied from GridCraft (https://github.com/storytold/gridcraft, `crates/numfmt`, MIT or Apache-2.0) at `b3acae6b7782ea236d0fb87a0121fd1ba2e14c2b`. The root `Cargo.toml` `[patch]`es that repository with this copy.

## Changes

Each is marked `(Studio addition.)` or `(Studio change.)` where it is made.

1. **The region's dates** (`lang.rs`): the short and the long date and the times that a workbook leaves to the machine, the days' and months' names of the language a format names, `aaa`, `[DBNum1]` and the Japanese years.
2. **General as Excel has it** (`decimal.rs`, `render.rs`): how many figures, when it goes to `E`, and no sign on what rounds away to nothing.
3. **Fractions** stop where Excel's search does, and a text section is for booleans and errors too.
4. `Cargo.toml` names the other crates by the repository and its revision, where upstream's names them by their place in the workspace.

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's. Then test it in a copy outside this repository that is its own workspace, with the changed crates beside it patched in: `cargo test --config <a file of the [patch] lines>`. `tests_excel.rs` holds what Excel 16.118 showed for each.
