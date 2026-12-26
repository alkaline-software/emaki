# wordcraft-pdf

The crate that writes a laid out document as a PDF, copied from WordCraft (https://github.com/storytold/wordcraft, `crates/pdf`, MIT or Apache-2.0) at `325e5a6157930d076816f41425d89fa37022cdf3`. The root `Cargo.toml` `[patch]`es that repository with this copy. It is given the layout the window drew, so a line and a page break where they broke there.

## Changes

Each is marked `(Studio addition.)` or `(Studio change.)` where it is made, all in `lib.rs`.

1. **No name of a program** goes in the file unless `PdfOptions::creator` says one.
2. **`PdfOptions::go_on`** is asked before each page, with its place: it says how far the writing is, and can end it (`PdfError::Stopped`).
3. **`PdfOptions::revisions`** says how changes are marked, the same options the window's drawing has.
4. **A face's file is shared**, where upstream copied it for each face: a Chinese one is tens of megabytes.
5. `Cargo.toml` names the other crates by the repository and its revision, where upstream's names them by their place in the workspace.
6. **Words turned with their shape** are drawn so (`Page::turns`).

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's.
