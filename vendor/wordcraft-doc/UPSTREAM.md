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
8. **An outline by its name, and a drawing's own markup** (`drawn.rs`, `ShapeExtra::preset`, `Float::kept`, `TextBody::inset`): upstream has nine shapes and read every other as the nearest of them, and saved that in its place.
9. **What lies over what, a drawing's name, and one that is hidden** (`Float::z`, `name`, `hidden`).
10. **A watermark is told from other drawings** (`InlineObject::is_watermark`, `ShapeExtra::vml`).
11. **The merge a document is set up for** (`MailMerge`, `Settings::mail_merge`).
12. **A curved connector** (`connector_segs`) is the two curves of the standard's `curvedConnector3`.
13. **A drawing of a kind there is no model of** (`Other` in `drawn.rs`, `Float::other`): ink and a 3D model are a picture here with their own markup beside it, `InlineObject::is_ink` for the first.
14. **How much shows through a diagram's fill** (`fade` of `GraphicItem::Path`).
15. **Words that stand upright in a shape that is turned** (`TextBody::upright`, `bodyPr/@upright`).
16. **The frame a paragraph stands in** (`ParaProps::frame`, `framed`): its attributes as the file has them.
17. **What a frame says** (`frame.rs`: `Frame`, `Cap`), read out of those attributes and written back into them, with what is not known here kept.
18. **Words counted in Chinese and Japanese** (`count_words`): each character is one, as Word counts them. Upstream parts words by spaces alone, so a paragraph of Chinese was one word.

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio addition" .` finds each), with the new revision here and in the root's `Cargo.toml`. Then `cargo test --lib` in this folder.
