# deckcraft-geom

The crate that knows the outline of every shape of Office, copied from DeckCraft (https://github.com/storytold/deckcraft, `crates/geom`, MIT or Apache-2.0) at `0ec0cc5e815caea982a7deec51bc437f3ba187ad`. The root `Cargo.toml` `[patch]`es that repository with this copy.

## Changes

Each is marked `(Studio addition.)` or `(Studio change.)` where it is made.

1. **Its shapes are those of craft-libs** (`preset.rs`, `preset/`, `preset_text.txt`), the same authors' later set (`crates/drawingml`, MIT or Apache-2.0, at `c09cc994ba803972cbf7ae7f0c911035a6f43ce4`, which Cargo has fetched for GridCraft), changed where one differed from PowerPoint: the ribbons, the scrolls, the no symbol and the pair of braces.
2. `Cargo.toml` names the other crates by the repository and its revision, where upstream's names them by their place in the workspace.

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's. Then test it in a copy outside this repository that is its own workspace, with the changed crates beside it patched in: `cargo test --config <a file of the [patch] lines>`. Each shape was looked at beside PowerPoint 16.118's own.
