# deckcraft-fonts

The crate that finds, reads and shapes with fonts, copied from DeckCraft (https://github.com/storytold/deckcraft, `crates/fonts`, MIT or Apache-2.0) at `0ec0cc5e815caea982a7deec51bc437f3ba187ad`. The root `Cargo.toml` `[patch]`es that repository with this copy.

## Changes

Each is marked `(Studio addition.)` or `(Studio change.)` where it is made.

1. **A font's file is mapped** (`open_file` in `fontdb.rs`), and the system pages in what is asked of it: read whole, each Chinese face held ten to seventy megabytes for the life of the app, and a deck held over eight hundred. It is the crate's one use of `unsafe`.
2. **Bytes are shared** (`FontData`, `FontFace::shared`, `FontDb::add_shared`): the same file serves this engine, the other one and the window, with no copy between them.
3. **A face under a name it is asked for by** (`FontDb::add_face`): the engine knows a family by one name, and a deck may say 微软雅黑 or Calibri Light. The app wrote a copy of the whole file with other names in it before.
4. `Cargo.toml` writes out what upstream's takes from its workspace.
5. **The font folders are read again** (`FontDb::look_again`) when the system says fonts were installed.
6. `STAND_IN` (`fontdb.rs`): the product names the open face drawn to the widths of one that is not here, which comes before the substitutes.
7. `IN_PLACE` (`fontdb.rs`): the product names what PowerPoint takes for a face that is not here, after its stand-in and before the substitutes.

## Taking a newer one

Copy the new crate's `src/`, `build.rs` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio" .` finds each), with the new revision here and in the root's `Cargo.toml`. Then test it in a copy outside this repository that is its own workspace: `cargo test --lib`.
