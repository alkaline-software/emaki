# deckcraft-text

The crate that lays out a slide's words, copied from DeckCraft (https://github.com/storytold/deckcraft, `crates/text`, MIT or Apache-2.0) at `0ec0cc5e815caea982a7deec51bc437f3ba187ad`. The root `Cargo.toml` `[patch]`es that repository with this copy.

## Changes

Each is marked `(Studio addition.)` or `(Studio change.)` where it is made.

1. **A line is 1.2 of its largest letters** (`LINE`, `line_box`), whatever the face; where its baseline is follows the face's measures for Windows. A closer line gives up what is above its letters, to three quarters of the line, and a wider one has its baseline there.
2. **Text made to fit goes down PowerPoint's own steps** (`FITS`), with its letters at whole points, its lines closer by a tenth or a fifth, and the room between paragraphs whole.
3. **Chinese, Japanese and Korean** (`face_chain`): where nothing names a face for them and the run's own is one of theirs, they are set in it; a plain space or figure beside them is in the Latin face; a bold is drawn on by the face the letters are in.
4. **No letters of a Latin word are joined.**
5. `Cargo.toml` names the other crates by the repository and its revision, where upstream's names them by their place in the workspace.
6. **An East Asian face that is not here** (`face_chain`) is set in what PowerPoint takes for it, before the theme's face for the script.

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's. Then test it in a copy outside this repository that is its own workspace, with the changed crates beside it patched in: `cargo test --config <a file of the [patch] lines>`. All of it was measured on PowerPoint 16.118's PDFs.
