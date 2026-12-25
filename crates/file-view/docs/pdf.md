# PDF

A PDF has a pane of its own (`Reader` in `src/reader.rs`), as a Word document has: the file's `Pane` makes it (`sync_reader`), gives it the sheet's room before each draw, and hands it the window's zoom, find, Navigation and Escape. Its tools are in the tools' row (`pane/bar.rs`), its page and zoom at the row's right end as every pane's are. It opens at Fit Page (`viewer.md`), by the width most of its pages have, and one wider page among them is whole in the room.

| File | What is in it |
|---|---|
| `reader.rs` | its state, opening, where the view stands, jumps and Back, the size, the selection, the keys |
| `reader/file.rs` | the file held open: sizes, links, headings, named places; which addresses open |
| `reader/layout.rs` | where the pages stand at a size and a turn: counting alone |
| `reader/tiles.rs` | what is drawn and in what order (`plan`), and the shelf it is kept on |
| `reader/work.rs` | the threads that draw and read, and cutting a drawing into squares |
| `reader/words.rs` `search.rs` `find.rs` | a page's letters in reading order; the folding a search goes by; the find and its card |
| `reader/view.rs` `side.rs` `strip.rs` | what is drawn: the pages and links, the panel beside them (`panel.rs`), the page and the zoom |
| `reader/places.rs` | where each file was left (`state/pages.json`) |
| `reader/faces.rs` | the system's faces for Chinese, Japanese and Korean that a file names and does not carry |
| `vendor/hayro/` | the rasterizer, with our changes (its `UPSTREAM.md`) |

## How a page comes to the screen

- A page is drawn **small and whole** first, some 640 pixels on its long side whatever the zoom, and over it in **squares** of 512 of the screen's pixels: those in view from the middle out, then half a screen ahead. A zoom is held to 256ths of a pixel a unit, so a pixel drawn is a pixel shown.
- The list of work is **replaced whole** at each view that asks for something else (`work::want`). What is no longer wanted leaves the list, and a drawing under way is stopped at the next thing it paints.
- A size on its way (a pinch, the window's edge) asks for no squares until it has stood still for `STILL`. Until its own squares are in, a page shows those of its last size, stretched.
- A page slow to read (a map, a scan) is drawn in blocks of two by two or four by four squares and cut up, since each drawing reads the page again. How slow is told by its small picture.
- A square all of one color is kept as the color.

## What it does

- **Keys.** Those a person may change are the PDF group of `shortcuts.rs`, heard only here: ⌥↓ and ⌥↑ the next page and the one before, ⌘[ and ⌘] back and forward, ⌥⌘G go to page, ⌥⌘0 the whole page, ⌘L and ⌘R rotate, ⌥⌘2 two pages, ⌥⌘I dark pages. The window's own ⌘+, ⌘-, ⌘0 (Fit Page) and ⌘F come through the pane. The rest are in `Reader::key`: Space and ⇧Space or the page keys for a screen, Home and End or ⌘↑ and ⌘↓, the arrows.
- **Back** has the places jumped from: a link, a heading, a small page, a page asked for, the first and the last. Scrolling and turning a page add none.
- **Dark pages** are on in the dark appearance and off in the light one, and each is remembered by itself. A paint is changed as it is painted, its hue kept; a picture is left, a scan of a page is darkened.
- **A link** shows its address, or its page, in a tooltip. Only `http`, `https` and `mailto` open (`file::opens`).
- **The find** begins at the page read now and shows what it has as it goes. Accents, ligatures, quotes, dashes and a word cut at a line's end are folded.
- **The place** in each file (page, how far down, size, turn, two pages, the list beside it) is written down a moment after the pages come to rest, for the 400 files last moved in.

## Rules

- **The file is never mapped.** A program that writes a PDF anew cuts it short first (LaTeX, at every run), and a mapping read past the end of its file stops the app with whatever was typed in other tabs. A file past `READ_WHOLE` is mapped from a clone with no name (`sys::snapshot`); where there can be none it is read.
- **A file written anew keeps its place and does not flash.** The old pages show until the new ones are drawn (`before`), and one half written is tried again while they stay.
- **Heights are `f64`.** A thousand pages at 1600% are past where an `f32` has a whole point left. The view's place is `Roll`, never a `ScrollHandle`, and the pages name themselves to the router with `name_own`.
- **Two by two, each side has the room of the widest page** (`layout::largest`), since the pages meet in the middle: by the widest pair, a page past its half was cut at the view's edge with nothing to scroll to it.
- **The shelf has room for all that is asked for** (`room_for`). With less, what was drawn ahead goes for what is drawn ahead and the drawing never ends. Check with the window at rest: it uses no more of the processor than any other file does.
- **What is asked for in a frame is touched in that frame** (`Shelf::get`, `Shelf::has`), which is what keeps it on the shelf and on the graphics card.
- **A picture let go of is dropped from the window too** (`drop_images`), after the frame, or the graphics card keeps it until the app quits.
- **The engine's panics stay on its threads.** Every call into it is in `catch_unwind`; a page it stops on is bare paper, and is not asked for again.

## Traps

- macOS's allocator keeps the room of large pictures freed, and `malloc_zone_pressure_relief` gives none of it back. A file of large pictures shows a footprint several times what is live; `heap` tells the two apart.
- A field says it changed at a Return too, so the find compares the words before it begins anew (`find_typed`).
- `use super::*` in a test module of a file that has gpui's names brings in gpui's `test` macro, which does not end. Name what the test needs.
- Highlights and notes the file has are drawn; none can be made.
- **What stands on a page is read apart from the page** (`words::read`): the page's own words first, then those written on it. In one reading, a mark the engine stopped on took every word of the page with it, and a mark with a letter as large as the page took every press.

## Measuring

`<NAME>_TIMING` prints when the first pages were drawn and when they were sharp. `FILE_VIEW_PDF=<file> cargo test -p file-view how_long -- --ignored --nocapture` prints what opening, drawing a page small and in squares, and reading all its words take.
