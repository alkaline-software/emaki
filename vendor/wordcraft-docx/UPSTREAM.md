# wordcraft-docx

The crate that reads and writes a Word file, copied from WordCraft (https://github.com/storytold/wordcraft, `crates/docx`, MIT or Apache-2.0) at `325e5a6157930d076816f41425d89fa37022cdf3`. The root `Cargo.toml` `[patch]`es that repository with this copy; the other crates of WordCraft are the repository's own, at the same revision.

## Changes

Each is marked `(Studio addition.)` where it is made.

1. **A patterned ground is the shade it looks.** `shd_fill` (`read/props.rs`) read a paragraph's, a cell's or a word's shading by its fill alone, and a pattern (`pct15` in black on white) came out as plain white. `inked` says how much of each pattern is its own color, and the ground is the two mixed by it.
2. **`w14:ligatures`, `w:beforeAutospacing`, `w:afterAutospacing` and `w:doNotUseHTMLParagraphAutoSpacing`** are read and written: what they are for is in `wordcraft-doc`'s `UPSTREAM.md`.
3. **The new underlines and borders, and every switch and setting under `w:compat`**, are read and written: upstream wrote its own `w:compat` over the file's.
4. **The parts nobody changed go back as they were** (`kept.rs`): the theme, the styles, the lists and the settings in the file's own text, a style or a list at a time where some changed, with its table of fonts, its web settings and its page of properties. Written from the model alone, a color lost its link to the theme and a table style its spacing.
5. `Cargo.toml` names the other crates by the repository and its revision, where upstream's names them by their place in the workspace. Its `tests/` are not here.

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio addition" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's. Then `cargo test --lib` in this folder.
