# hayro-interpret

What reads a PDF's pages for `hayro`, copied from crates.io at 0.8.0 (https://github.com/LaurenzV/hayro, MIT OR Apache-2.0). The root `Cargo.toml` `[patch]`es crates.io with this copy. The parser (`hayro-syntax`) and the tables of letters (`hayro-cmap`) are the registry's.

## Changes

Each is marked `(Studio addition.)` where it is made, all but the last two in `src/font/`.

1. **An embedded font with no table of its words has them** (`cid.rs`, `unicode_of_font`). Upstream looks in the font's collection (Adobe-GB1, CNS1, Japan1, Korea1) for a font that is not in the file, and has no words for one that is and says nothing: every letter of a page in such a font was missing from the selection, the find and a copy. Many Chinese and Japanese files are written so, and a program that writes marked pages anew embeds fonts in them so.
2. **A letter a table leaves out is looked for as in a font with none**, in place of having no word.
3. **The embedded font's own table is read last** (`mod.rs`, `glyphs_to_unicode`), for a font of its maker's own order (`cid.rs`) and a TrueType one whose codes have no names (`true_type.rs`).
4. **A drawn font's letters are told by their names** where the names are letters' (`type3.rs`).
5. `Cargo.toml` has no example and no dev-dependency.
6. **Some annotations can be left out** (`src/interpret/mod.rs`, `skip_annotation`): the words of a loupe are the page's own a second time.
7. **An annotation clear of what is being drawn is not read** (`src/interpret/mod.rs`): a square of a page read all that stands on the page.

## Taking a newer one

Copy the new crate's `src/`, `assets/` and `Cargo.toml` over this, and put the seven back: `grep -rn "Studio addition" src` finds each. The version must stay one `vendor/hayro` fits. `tests` in `file-view`'s `reader/work.rs` (`a_face_that_says_no_words_has_them`) fails without the first.
