# hayro

The PDF rasterizer, copied from crates.io at 0.8.0 (https://github.com/LaurenzV/hayro, MIT OR Apache-2.0). The root `Cargo.toml` `[patch]`es crates.io with this copy. The interpreter is in `vendor/hayro-interpret`, with changes of its own; the parser (`hayro-syntax`) is the registry's. Upstream's `render` draws a page white and to its end, and its renderer is private, so neither of the two things below can be done from outside it.

## Changes

Each is marked `(Studio addition.)` where it is made.

1. **Dark pages.** `RenderSettings::night` and `NIGHT_PAPER`; `src/night.rs` is new and is a port of Darkline's (https://github.com/anomalyco/darkline, MIT OR Apache-2.0, Copyright (c) 2026 Anomaly). A paint is given its dark counterpart as it is painted (`paint.rs`, `Renderer::ink`; a stencil's in `image.rs`), multiply and screen change places (`convert_blend_mode`), a layer laid over the page as a highlighter is told from the rest (`mask.rs`), a soft mask's own colors are kept, a picture is kept unless it is a scanned page (`night::adapt`), and words that stand on something left light, a yellow box or a picture, keep the color they were written in (`Renderer::on_light`; this last is ours). The paper and the ink are grays of no hue, where Darkline's are blue: the one page lies in windows of every accent.
2. **A drawing that ends early.** `render_into_until` takes a flag and unwinds with `Stopped` at the next thing drawn once it is set.
3. **A tile of a page skips the rest of it.** Fills, letters and pictures that miss what is being drawn are neither outlined nor decoded (`Renderer::misses_target`).
4. `RenderCache::interpreter` hands out the interpreter's cache, so a page's words are read with the fonts its drawing read.
5. **A picture scaled down is drawn pixel for pixel** (`image.rs`, `whole`). Upstream scales it to a whole number of pixels and then draws that into a place a part of a pixel smaller by the nearest pixel, which leaves a row out: a line of a scan lost its foot.
6. `Cargo.toml` has no example and no dev-dependency.

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this, and put the six back: `grep -rn "Studio addition" src` finds each. The version must stay one the registry's `hayro-interpret` fits, and `Cargo.lock` keeps every other pin.
