# wordcraft-formats

The crate that reads and writes plain text, Markdown, HTML, RTF, OpenDocument Text and LaTeX, copied from WordCraft (https://github.com/storytold/wordcraft, `crates/formats`, MIT or Apache-2.0) at `325e5a6157930d076816f41425d89fa37022cdf3`. The root `Cargo.toml` `[patch]`es that repository with this copy; the other crates of WordCraft are the repository's own, at the same revision.

## Changes

Each is marked `(Studio addition.)` where it is made.

1. **Cells merged down in an .odt** (`odt.rs`): a file that has the span and leaves out the cells under it (pandoc's) had the rest of each row moved a column to the left.
2. **Footnotes and endnotes in an .odt and an .rtf** (`Inline::Note` in `model.rs`), read and written with what they say: upstream passed over them, and a save dropped them.
3. **A picture in Markdown** (`markdown.rs`) is written into it as a `data:` address, which the reader already takes: upstream named an `image.png` there was none of.
4. **A table's columns and rows in an .odt and an .rtf** (`widths` and `heights` of `FTable`): how wide each column is and how tall a row asks to be, read and written. Upstream read neither and gave every column one width, and in an .rtf a cell over two columns came back as a cell of one (`columns` in `rtf.rs`).
5. `Cargo.toml` writes out what upstream's takes from its workspace.

What it still passes over in an .odt or an .rtf is told by `left_out` in file-view's `word/kept.rs`, so such a file is never written over. A change here that reads more goes there too.

## Taking a newer one

Copy the new crate's `src/` over this and put the changes back (`grep -rn "Studio addition" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's. Then `cargo test --lib` in this folder.
