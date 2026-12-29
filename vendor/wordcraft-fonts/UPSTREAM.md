# wordcraft-fonts

The crate that finds, reads and shapes with fonts, copied from WordCraft (https://github.com/storytold/wordcraft, `crates/fonts`, MIT or Apache-2.0) at `325e5a6157930d076816f41425d89fa37022cdf3`. The root `Cargo.toml` `[patch]`es that repository with this copy.

## Changes

Each is marked `(Studio addition.)` or `(Studio change.)` where it is made.

1. **A font's file is mapped** (`open_file` in `fontdb.rs`), and the system pages in what is asked of it: read whole, each Chinese face held ten to seventy megabytes for the life of the app, and a deck held over eight hundred. It is the crate's one use of `unsafe`.
2. **Bytes are shared** (`FontData`, `FontFace::shared`, `FontDb::add_shared`): the same file serves this engine, the other one and the window, with no copy between them.
3. **The fonts it ships** are in `fonts/` here, where upstream keeps them in its workspace's `assets/fonts/`.
4. **A line's height as Windows measures it** (`FontFace::windows_metrics`), which the workbook's rows go by there.
5. **A glyph that is a picture** (`FontDb::glyph_picture`), an emoji's, and where it stands on the line. The renderer fills outlines alone, so file-view puts these on the page itself (`word/emoji.rs`).
6. **A face added is found** (`add_shared` moves `generation`): a family looked for before it came was set in its stand-in for the life of the app.
7. **The font folders are read again** (`FontDb::look_again`) when the system says fonts were installed, and whether anything changed is told.
8. `Cargo.toml` writes out what upstream's takes from its workspace.
9. **Stand-ins** (`word.rs`: `STAND_INS`, `stand_in`, `EAST_ASIAN`, `east_asian_line`; `fontdb.rs`: `add_named`): an open face drawn to the widths of one of Office's comes before every other substitute, an East Asian face is set in another of its kind, and a file a document carries is known by the name its text uses.
10. **What a list of fonts is made from** (`InstalledFace`, `FontDb::installed`, `scans`, `FontFace::postscript_name`): every installed face by its family, its style, the family name Word writes for it and its names in other languages. The names an old Mac font has in Big5, GBK, Shift JIS and EUC-KR are among those (`macs_names`, with `encoding_rs`), and so are its style's, and whether its letters are all as wide.
11. **What Office takes for a face that is not here** (`missing.rs`; `in_place`, `near`, `lent` and `resolve` in `word.rs`): by what the file says of it, where upstream went by the name alone and set every face it did not know in a sans.

## Taking a newer one

Copy the new crate's `src/`, `build.rs` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio" .` finds each), with the new revision here and in the root's `Cargo.toml`. Then `cargo test --lib` in this folder.
