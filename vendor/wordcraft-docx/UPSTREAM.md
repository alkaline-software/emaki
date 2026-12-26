# wordcraft-docx

The crate that reads and writes a Word file, copied from WordCraft (https://github.com/storytold/wordcraft, `crates/docx`, MIT or Apache-2.0) at `325e5a6157930d076816f41425d89fa37022cdf3`. The root `Cargo.toml` `[patch]`es that repository with this copy; the other crates of WordCraft are the repository's own, at the same revision.

## Changes

Each is marked `(Studio addition.)` where it is made.

1. **A patterned ground is the shade it looks.** `shd_fill` (`read/props.rs`) read a paragraph's, a cell's or a word's shading by its fill alone, and a pattern (`pct15` in black on white) came out as plain white. `inked` says how much of each pattern is its own color, and the ground is the two mixed by it.
2. **`w14:ligatures`, `w:beforeAutospacing`, `w:afterAutospacing` and `w:doNotUseHTMLParagraphAutoSpacing`** are read and written: what they are for is in `wordcraft-doc`'s `UPSTREAM.md`.
3. **The new underlines and borders, and every switch and setting under `w:compat`**, are read and written: upstream wrote its own `w:compat` over the file's.
4. **The parts nobody changed go back as they were** (`kept.rs`): the theme, the styles, the lists and the settings in the file's own text, a style or a list at a time where some changed, with its table of fonts, its web settings and its page of properties. Written from the model alone, a color lost its link to the theme and a table style its spacing.
5. `Cargo.toml` names the other crates by the repository and its revision, where upstream's names them by their place in the workspace. Its `tests/` are not here.
6. **Every part of the package that is not known is kept** with its relationship and its content type (`keep_others` in `read/embed.rs`, `kept_rels` in `write/embed.rs`): `stylesWithEffects.xml`, the thumbnail, the people, the glossary and the comments' ids were lost at a save.
7. **A drawing's own properties go back where nothing of them is another** (`keep_drawn` in `read/story.rs`, `kept_props` and `kept_fill` in `write/story.rs`, `drawn.rs` for the tests): a fill of several colors, dashes, a picture's frame, the vector picture beside it, a link, the room round a box's words. A shape filled with a picture is a shape; it was read as the picture.
8. **Every outline has its own name and guides** (`preset_of` in `read/shape_style.rs`), `nearest_kind` says which kind stands for it.
9. **Watermarks** (`watermark.rs`): written as Word writes them in the headers, found, changed and taken out; other VML goes back as it was (`kept_pict`).
10. **Fields in a field's code** are read as `{ … }` and written as fields (`nested` in `write/story.rs`); a field's result over several paragraphs is a range; `TOA` is one.
11. **`w:mailMerge`** is read and written, and one setting turned leaves the rest of the file's own (`changed_settings` in `kept.rs`).
12. **A table style's bands and ground** are written where Word reads them (`w:tblStyleRowBandSize`, the style's own `w:tcPr`).
5. **The SVG beside a picture** (`asvg` in `xml.rs`): an element of a namespace this list has not is dropped from an object that is kept.
6. `Cargo.toml` names the other crates by the repository and its revision, where upstream's names them by their place in the workspace. Its `tests/` are not here.
7. **What a namespace unknown here says is kept** (`own_prefix` in `xml.rs`), under its own prefix, and an `mc:Choice` keeps the declarations its `Requires` needs. It was dropped, and ink and a model with it.
8. **A run's `mc:AlternateContent` with a kind of drawing there is no model of** (`read_other`, `sized`): shown as the picture of its Fallback and written as it was read, or with a drawing in each branch.
9. **A diagram keeps its own parts** and is no longer read into the engine's eight layouts; its shapes are drawn by `deckcraft-geom`, which has every outline, so this crate depends on it. A fill's `a:alpha` is read (`see_through`).
10. **A diagram may be without its layout, its style and its colors** (`definitions` in `read/embed.rs`): their ids then name no part, `rIdOwn-lo` and the like. Word draws a diagram by the definition in the file and never by the drawing beside it, and only where the file has none by its own; it writes them in when it saves.
11. **A tint and a shade are mixed in linear light** (`mix` in `read/drawing_color.rs`), as Office mixes them: a new shape's edge is `042433` where it was `030E14`.
12. **A paragraph's frame** (`w:framePr`) is read and written, a drop cap's own attributes too.
13. **A drop cap is written as Word writes one**: its letter on a line of an exact height, with its size, its place and its distance from the text, and read back the same (`merge` in `read/story.rs`, `write/story.rs`).

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio addition" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's. Then `cargo test --lib` in this folder.
