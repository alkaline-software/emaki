# Vendored gpui

Source: https://github.com/zed-industries/zed
Revision: ce48461eaadd16c65c31f835511ab96bd3b6e746 (the revision Cargo.lock pins for every zed crate)
Crate: crates/gpui, copied as it is from that revision without its examples, tests and docs (the `[[example]]` sections are taken out of its manifest), with the upstream LICENSE-APACHE beside it. The workspace Cargo.toml here is zed's `[workspace.package]`, its whole dependency table with each sibling crate's `path` replaced by the zed git source, and its lints, so the crate builds unchanged against the same siblings Cargo.lock already names.

Emaki's root Cargo.toml takes this copy over the git source with a `[patch]` section. The patch applies to every crate that takes gpui from that source, the vendored gpui-component included, so the build still has one gpui. The pin stays in Cargo.lock: moving it (`cargo update -p gpui --precise <rev>`) moves the siblings, and this copy has to be made again from the new revision, with the changes below carried over, or dropped when the revision no longer needs them.

## Changes made here

Each is marked `(Emaki addition.)` in the source, so a diff against the upstream revision finds them.

1. `crates/gpui/src/text_system/line_wrapper.rs`: where a line may break is one rule for both wrappers, `breaks_before`, with UAX #14's main prohibitions: a mark that closes or ends (`?`, `,`, `)`, `。`, `」`, a small kana, `ー`: `no_line_start`) never begins a line, nothing follows an opening mark (`(`, `“`, `「`: `no_line_end`) onto the next line without it, and a word may begin a line after any mark a line may end on as well as after a space (`foo?b=2`, `a/b`). Upstream treated most closing punctuation as part of the word before it but left `?` and `/` as break opportunities so URLs could wrap, and every CJK character, punctuation included, as one, so "?" and "。" began lines whenever the word before them filled one. A run of narrow no-break spaces (U+202F) that follows a place a line may break is a place too, before each of its spaces, and none of them makes a line too long (`code_room`): Emaki's markdown view sets code among words between such spaces, and a line that a wrap begins with code begins with its last one, the plate's padding, leaving the margin at the end of the line before. The shaped line's wrapper (`line_layout.rs`, `compute_wrap_boundaries`), which wrapped text in an element goes through, calls `breaks_before` and `code_room` too: with a rule of its own it went on beginning lines with "，" and "。". The word joiner (U+2060) is a word character.
2. `crates/gpui/src/text_system/line_layout.rs`, `snap_to_cells`, and `unicode-width` in the manifest: text in a monospace face (one whose `i`, `M` and `0` are as wide) is set on that face's grid when a line is laid out, a character one cell, a wide one (East Asian width W or F) and a glyph drawn as an emoji two, a control character its own advance; text set right to left and a line given `force_width` are left as shaped. Upstream set each glyph at its face's advance, so a character from a fallback face (an emoji, a Chinese character) put the rest of a line of code off its columns.
3. `crates/gpui/src/elements/image_cache.rs`, `ImageCacheElement::prepaint`: the cache is on the stack for the children's prepaint, as it is for their layout and paint. An element that lays out what it holds as it is placed (the toolkit's markdown view measures its pictures there) found no cache and read each picture through the app's asset cache, decoded whole and kept until the app quits, and with a cache that hands out another picture at paint (a moving one's next frame) the frame laid out was not the one painted.
4. `crates/gpui/src/elements/img.rs`, `Img::paint`: the frame painted is one the picture painted has. The picture is asked for again to paint and may not be the one laid out; a frame index past its last aborted the app in `paint_image`.

### `crates/gpui_apple`

gpui's Metal renderer for a Mac, from the same revision, carried beside gpui because its build reads gpui's source in the folder next to it. Each change is marked `(Emaki addition.)`.

1. `src/metal_renderer.rs`, `new_offscreen`, `surface_texture` and `render_to_texture`: a renderer with no layer, and a scene drawn into a texture of an IOSurface with word given once the graphics processor is done. A panel beside another app is drawn so (`docs/beside.md`). Upstream's own offscreen renderer is for tests and reads the pixels back.
2. `src/gpui_apple.rs`: two lints allowed that zed's workspace sets.

### `crates/gpui_macos`

gpui's Mac side, from the same revision. Cargo.lock names it with no source, as it does `gpui_apple`: with the git source left there, cargo resolves the crate anew against zed's newest revision and fails.

1. `src/text_system.rs`, `Face`: a font Core Text hands back with a line is known by its PostScript name, its glyph count and its version. Upstream knows it by the name alone, and with two versions of a font on the Mac draws a character found in one from the other.
2. `src/gpui_macos.rs`: `MacTextSystem` is open, for Emaki's test of the first change (`fonts.rs`), and two lints allowed that zed's workspace sets.

## When this copy can go

Upstream's wrapper on `main` was rewritten on UAX #14 boundaries (`unicode_segmentation`, October 2026). The second change has no upstream counterpart and has to be carried over to a new copy, and so do the third and fourth unless upstream has made them. When the pin moves to a revision with that wrapper and the grid is no longer wanted, delete `vendor/gpui` (less `crates/gpui_apple`, which the panel needs, and `crates/gpui_macos` unless upstream tells two versions of a font apart), the `[patch."https://github.com/zed-industries/zed"]` section of the root Cargo.toml, and the note in docs/platform.md.
