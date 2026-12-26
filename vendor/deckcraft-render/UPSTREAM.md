# deckcraft-render

The crate that draws a slide, copied from DeckCraft (https://github.com/storytold/deckcraft, `crates/render`, MIT or Apache-2.0) at `0ec0cc5e815caea982a7deec51bc437f3ba187ad`. The root `Cargo.toml` `[patch]`es that repository with this copy.

## Changes

Each is marked `(Studio addition.)` or `(Studio change.)` where it is made.

1. **A chart is drawn by `gridcraft-chart`** (`chart.rs`), the drawing the sheets have, so there is one for both.
2. **A table is drawn by `deckcraft_pptx::tables::look`** (`table.rs`), part over part, each with its own lines; `table_bold` tells a cell's weight to who measures it, and `table_look` all its style says, its ink among it. A cell joined over several rows makes the last of them grow with its words.
3. **Gradients** (`mixed` in `paint.rs`): two colors alone lean to the light, three or more are mixed by their numbers.
4. **Patterns** (`bits` in `paint.rs`): PowerPoint's own 8 by 8 marks, a point each, open to whoever reads a pattern by them.
5. **Effects** (`lib.rs`): a blur is a third of what the file says; soft edges are drawn in from the shape's outline and leave nothing at it; a shadow is slanted about the point it is aligned by; an inner shadow is on the side the shadow falls to; a reflection has the shape's words and the strength the file says; the shadow of a shape with no fill is its line's and its words'.
6. `Cargo.toml` names the other crates by the repository and its revision, where upstream's names them by their place in the workspace.
7. `src/placed.rs` (`PlacedLink::words`): whether a link is on words or on a whole shape. Marked `(Studio.)`.
8. **What a slide asks of its canvas can be kept** (`src/canvas.rs`, `record_slide` in `lib.rs`): everything draws through a `RenderContext` of its own, which paints pixels as before or keeps each call on a tape, which `deckcraft-pdf` writes as shapes and text. `chart.rs`, `table.rs`, `paint.rs` and `morph_text.rs` name that one where they named the renderer's.
9. **What a file has no word for is done once to a picture** (`src/artistic.rs`): `bake` gives the outcome as a PNG, with the 22 artistic effects by the file's names (`EFFECTS`), sharper or softer, warmer or cooler, and more or less colored; `look_of` is the same small, for a gallery. `paint.rs` draws the outcome where there is one, and two colors by their numbers (`images.rs`).
10. **A table's lines in dashes, a cell's slanting lines** (`table.rs`), and a table's shadow, which is that of the cells with something in them.
11. **A sound with a picture of its own is drawn as that**, with no mark over it.
12. **A table's bevels, inner shadow and reflection** (`bevel.rs`, `table.rs`, `lib.rs`): its cells are drawn apart from its words, which no effect has. A reflection ends at the opacity the file says, and an inner shadow's blur, a shape's too, is no longer scaled twice.
13. **A thing the engine knows none of is drawn as its picture** (`ShapeKind::Opaque`): upstream drew nothing in its place.

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's. Then test it in a copy outside this repository that is its own workspace, with the changed crates beside it patched in: `cargo test --config <a file of the [patch] lines>`. All of it was read off PowerPoint 16.118's window and its PDFs.
