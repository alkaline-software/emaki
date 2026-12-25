# wordcraft-doc

The model of a Word document, copied from WordCraft (https://github.com/storytold/wordcraft, `crates/doc`, MIT or Apache-2.0) at `325e5a6157930d076816f41425d89fa37022cdf3`. The root `Cargo.toml` `[patch]`es that repository with this copy; `vendor` has three more of its crates, and the rest are the repository's own, at the same revision.

## Changes

Each is marked `(Studio addition.)` where it is made.

1. **Kerning and ligatures are asked for** (`CharProps::ligatures`, `ResolvedChar::kerned` and `ligatures`): Word sets text without either unless the run or its style says so.
2. **A space Word chooses** (`AUTO_SPACE`, `ResolvedPara::auto_space`): a paragraph's space before or after may be Word's own, 14pt.
3. **Spaces that add up** (`Settings::spaces_add_up`): the document's word for adding the space after a paragraph to the next one's before.
4. **Seven more underlines and seventeen more borders** (`Underline`, `BorderStyle`): upstream read them as a near one, and saved that in their place.
5. **The document's compatibility switches** (`Settings::compat_on`, `compat_set`), kept as they were read.
6. **A paragraph deleted whole leaves the next as it was** (`delete_range` in `edit.rs`): upstream gave what followed the deleted one's form, so the text under a heading taken out became a heading.
7. **A paragraph pasted keeps its looks and leaves the others theirs** (`insert_fragment` in `edit.rs`): upstream gave what is pasted at a paragraph's start that paragraph's form, and what follows it the form of the last one pasted, so a line pasted over a heading became a heading and the heading plain text.

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio addition" .` finds each), with the new revision here and in the root's `Cargo.toml`. Then `cargo test --lib` in this folder.
