# wordcraft-metafile

The crate that draws a Windows metafile (EMF, WMF), the form charts and drawings are often pasted into Word as, copied from WordCraft (https://github.com/storytold/wordcraft, `crates/metafile`, MIT or Apache-2.0) at `325e5a6157930d076816f41425d89fa37022cdf3`. The root `Cargo.toml` `[patch]`es that repository with this copy; the other crates of WordCraft are the repository's own, at the same revision.

## Changes

Each is marked `(Studio addition.)` where it is made.

1. **Words are drawn.** Upstream drew a metafile's lines and shapes and left its words out, so a chart had no labels. `text.rs` turns them into outlines in a face from `wordcraft-fonts`, with the font, the color, the anchor and the letters' places the file gives (`emf.rs`, `wmf.rs`, `canvas.rs`).
2. `Cargo.toml` names the other crates by the repository and its revision, where upstream's names them by their place in the workspace. `wordcraft-fonts` is one more of them.

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio addition" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's. Then `cargo test --lib` in this folder.
