# deckcraft-pdf

The crate that writes a deck as a PDF, copied from DeckCraft (https://github.com/storytold/deckcraft, `crates/pdf`, MIT or Apache-2.0) at `0ec0cc5e815caea982a7deec51bc437f3ba187ad`. The root `Cargo.toml` `[patch]`es that repository with this copy.

## Changes

Each is marked `(Studio addition.)` or `(Studio change.)` where it is made.

1. **A slide is written as shapes, pictures and text** (`src/vector.rs`), where upstream put a picture of the slide with invisible words over it. What is written is what the renderer asked of its canvas (`deckcraft_render::record_slide`), so a slide has one drawing for the window and for the file; it is sharp at any size and a fraction as large. What a PDF has no words for, a blurred shadow or a glow, stays a picture of that part alone.
2. **Notes longer than their page go on on the next**; upstream left out what did not fit. A letter the notes' face lacks is set in one that has it.
3. **A face that cannot be cut down** (or may not go in a file) has its letters drawn as outlines, and the file is written again; upstream failed.
4. **`PdfOptions::numbers`** puts each slide's number on notes and handouts, **`creator`** names a program or none, and **`go_on`** is asked before each page and can end the writing.
5. `dpi` and `text_layer` are kept because the engine sets them, and nothing goes by them. The tests that read them are changed.
6. `Cargo.toml` names the other crates by the repository and its revision, where upstream's names them by their place in the workspace.

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's.
