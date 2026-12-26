# deckcraft-pptx

The crate that reads and writes a deck's file, copied from DeckCraft (https://github.com/storytold/deckcraft, `crates/pptx`, MIT or Apache-2.0) at `0ec0cc5e815caea982a7deec51bc437f3ba187ad`. The root `Cargo.toml` `[patch]`es that repository with this copy.

## Changes

Each is marked `(Studio addition.)` or `(Studio change.)` where it is made.

1. **Every table style of PowerPoint** (`tables.rs`): a style is known by its number, and `look` says how it is drawn, a file's own styles too (`learn`). A number nobody knows is a plain black grid, as PowerPoint draws it. A side a style leaves unsaid is black there, so one with no line says so.
2. **A shape's words with no place said are at its top** as a file is read, and in its middle as one made here is written.
3. **A chart says its own look** (`write/chart.rs`): the sizes, the grays, the gaps and the colors of a new chart of PowerPoint's. One that says nothing is drawn there in black at 10 points.
4. **A chart is read and written by itself** (`read_chart`, `write_chart` in `lib.rs`), so a change of one can be put into the part the file has.
5. **A diagram's words stand where its drawing says** (`words_apart` in `read/shapes.rs`): `dsp:txXfrm` was not read, and words in a box turned a quarter stood on their side.
6. **Clips** (`read/timing.rs`, `write/timing.rs`): a clip's own node (how loud, over and over, hidden while it is still, a narration) is read and written with or without animations, and its command says what it is told to do. A transition's sound says its name, whether it goes on and whether it stops the one before.
7. **Motion paths by PowerPoint's numbers** (`PATHS` in `maps.rs`), and a shape effect's way read from its filter.
8. **A picture with what `a:blip` has no word for** (`done_to` in `write/dml.rs`, `layer` in `read/dml.rs`): the blip is the outcome and the picture as it came is under it in `a14:imgLayer`, in a part of its own (`first_parts`). One part named as both is a broken file to PowerPoint, which gives parts of the same bytes one part as it saves, so an original has a mark that nothing draws (`src/original.rs`).
9. **Things made here in their own XML** (`opaque` in `write/shapes.rs`): `studio:<number>:<kind>` in it is a file or a slide of the deck and is given its relation as it is written, and one that is moved says its place in each of its ways of being drawn.
10. **A table's effects**, in `a:tblPr`.
11. **A chart's dots are in its series' color** (`write/chart.rs`), and a scatter given a color has no line between them.
12. **An answer in the earlier kind of comments is read under the one it answers**, by `p15:parentCm`.
13. **Two extensions of `presProps.xml` are read**: a clip's controls in the show, and a file to be opened to be read.
14. **What is described and what stands where** (`describe` and `stand_at` in `write/shapes.rs`): the words for who cannot see it are written for a thing in its own XML, and ink and a 3D model say their place in the branch that has them, the model's box beginning at nothing and its view as large as the box.
15. **A stand-in's locks are its own** (`free` in `read/mod.rs`): the picture for a program with no models is held fast, and the model is not.
16. **The master of the handouts is read**, and the ground of it and of the notes' (`read/mod.rs`).
17. **A cell's bevel** (`cell3D` in `a:tcPr`), read and written as PowerPoint does.
18. `Cargo.toml` names the other crates by the repository and its revision, where upstream's names them by their place in the workspace.

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's. Then test it in a copy outside this repository that is its own workspace, with the changed crates beside it patched in: `cargo test --config <a file of the [patch] lines>`.
