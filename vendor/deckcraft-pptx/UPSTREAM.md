# deckcraft-pptx

The crate that reads and writes a deck's file, copied from DeckCraft (https://github.com/storytold/deckcraft, `crates/pptx`, MIT or Apache-2.0) at `0ec0cc5e815caea982a7deec51bc437f3ba187ad`. The root `Cargo.toml` `[patch]`es that repository with this copy.

## Changes

Each is marked `(Studio addition.)` or `(Studio change.)` where it is made.

1. **Every table style of PowerPoint** (`tables.rs`): a style is known by its number, and `look` says how it is drawn, a file's own styles too (`learn`). A number nobody knows is a plain black grid, as PowerPoint draws it. A side a style leaves unsaid is black there, so one with no line says so.
2. **A shape's words with no place said are at its top** as a file is read, and in its middle as one made here is written.
3. **A chart says its own look** (`write/chart.rs`): the sizes, the grays, the gaps and the colors of a new chart of PowerPoint's. One that says nothing is drawn there in black at 10 points.
4. **A chart is read and written by itself** (`read_chart`, `write_chart` in `lib.rs`), so a change of one can be put into the part the file has.
5. `Cargo.toml` names the other crates by the repository and its revision, where upstream's names them by their place in the workspace.

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's. Then test it in a copy outside this repository that is its own workspace, with the changed crates beside it patched in: `cargo test --config <a file of the [patch] lines>`.
