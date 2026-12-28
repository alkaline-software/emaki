# wordcraft-docbin

The crate that reads an older Word document (.doc), copied from WordCraft (https://github.com/storytold/wordcraft, `crates/docbin`, MIT or Apache-2.0) at `325e5a6157930d076816f41425d89fa37022cdf3`. The root `Cargo.toml` `[patch]`es that repository with this copy; the other crates of WordCraft are the repository's own, at the same revision.

## Changes

Each is marked `(Studio addition.)` where it is made.

1. **Raised and lowered letters** (`C_ISS` in `fmt.rs`): upstream knew them only by how far they are moved, and a file that says superscript or subscript, as Word's own Font card does, had them flat.
2. `Cargo.toml` writes out what upstream's takes from its workspace.
3. **The font table is kept** (`font_table` in `stsh.rs`) as a .docx has it: each face's other name, PANOSE number, character set, family and pitch, by which one that is not here is set in another.

## Taking a newer one

Copy the new crate's `src/` over this and put the changes back (`grep -rn "Studio addition" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's. Then `cargo test --lib` in this folder.
