# PDF

A PDF has a pane of its own (`Reader` in `src/reader.rs`), as a Word document has: the file's `Pane` makes it (`sync_reader`), gives it the sheet's room before each draw, and hands it the window's zoom, find, Navigation and Escape. Its tools are in the tools' row (`pane/bar.rs`), its page and zoom at the window's foot as every pane's are. It opens at Fit Page (`viewer.md`), by the size most of its pages have, and a wider one among them has a smaller size of its own, whole in the room.

| File | What is in it |
|---|---|
| `reader.rs` | its state, opening, where the view stands, jumps and Back, the size, the selection, the keys |
| `reader/file.rs` | the file held open: sizes, links, headings, named places; which addresses open |
| `reader/layout.rs` | where the pages stand at a size and a turn: counting alone |
| `reader/tiles.rs` | what is drawn and in what order (`plan`), and the shelf it is kept on |
| `reader/work.rs` | the threads that draw and read, and cutting a drawing into squares |
| `reader/words.rs` `search.rs` `find.rs` | a page's letters in reading order; the folding a search goes by; the find and its card |
| `reader/view.rs` `side.rs` `strip.rs` | what is drawn: the pages and links, the panel beside them (`panel.rs`), and what the foot says of them |
| `reader/marks.rs` | what is done to the file: the changes, undo, showing them, saving, drafts |
| `reader/hand.rs` | the pointer on marks and fields, a tool in the hand, the keys, the clipboard |
| `reader/over.rs` | what stands over the pages for it: a mark in the hand, its handles, words being typed, a card |
| `reader/tools.rs` | the marking tools in the row, their cards, the right click's menu |
| `reader/sign.rs` | the signatures' card: those kept, the sheet one is made on, and one put on the page |
| `reader/drops.rs` | the card of a line's width, way and ends, the one of what the file says of itself, and the ground both and the signatures' stand on |
| `reader/area.rs` | a part of a page chosen by a box: copied, cropped to, redacted |
| `reader/leaves.rs` `list.rs` | the pages turned, moved, cropped, taken out and brought, bookmarks; the list of bookmarks and marks beside them |
| `reader/picked.rs` `contact.rs` | pages chosen among the small ones and what is done to all of them; the contact sheet |
| `reader/glass.rs` | the magnifier over the pages, and what a loupe in the hand shows |
| `reader/owner.rs` | what a file's owner lets the rest do, and the card that asks for the owner's password |
| `file-core/src/pdf_marks/` | the writer: a file's marks and fields read, and everything done to it written after its own bytes. `shapes.rs` has the star, the six-sided shape and the bubble, `redrawn.rs` a page made of a picture of one |
| `file-core/src/signatures.rs` | ink out of a hand's movement or a picture, and where a person's signatures are kept |
| `reader/places.rs` | where each file was left (`state/pages.json`) |
| `reader/faces.rs` | the system's faces for Chinese, Japanese and Korean that a file names and does not carry |
| `vendor/hayro/` `vendor/hayro-interpret/` | the rasterizer and what reads a page for it, with our changes (each one's `UPSTREAM.md`) |

## How a page comes to the screen

- A page is drawn **small and whole** first, some 640 pixels on its long side whatever the zoom, and over it in **squares** of 512 of the screen's pixels: those in view from the middle out, then half a screen ahead. A zoom is held to 256ths of a pixel a unit, so a pixel drawn is a pixel shown.
- The list of work is **replaced whole** at each view that asks for something else (`work::want`). What is no longer wanted leaves the list, and a drawing under way is stopped at the next thing it paints.
- A size on its way (a pinch, the window's edge) asks for no squares until it has stood still for `STILL`. Until its own squares are in, a page shows those of its last size, stretched.
- A page slow to read (a map, a scan) is drawn in blocks of two by two or four by four squares and cut up, since each drawing reads the page again. How slow is told by its small picture.
- A square all of one color is kept as the color.

## What it does

- **Keys.** Those a person may change are the PDF group of `shortcuts.rs`, heard only here: ⌥↓ and ⌥↑ the next page and the one before, ⌘[ and ⌘] back and forward, ⌥⌘G go to page, ⌥⌘0 the whole page, ⌘L and ⌘R rotate, ⌥⌘2 two pages, ⌥⌘6 the contact sheet, ⌥⌘I dark pages. The window's own ⌘+, ⌘-, ⌘0 (Fit Page) and ⌘F come through the pane. The rest are in `Reader::key`: Space and ⇧Space or the page keys for a screen, Home and End or ⌘↑ and ⌘↓, the arrows.
- **Back** has the places jumped from: a link, a heading, a small page, a page asked for, the beginning and the end. Scrolling and turning a page add none, and a jump that moves nothing adds none.
- **A jump** goes by `sight.rs`: a place on a page stands in the upper part of the view with what leads up to it on its own page, never the page before. A page asked for is at its top. Home and End, and ⌘↑ and ⌘↓, go to the very beginning and the very end. The heading pressed is the one lit until the view leaves it, though it may be too near the end to stand where the one being read does.
- **A drag past the edge** takes the pages along, sideways too where they are wider than the room, by the clock: a screen of more frames a second is no faster.
- **The magnifier** (the ` key, as in Preview) goes with the pointer. A pinch or ⌘ and the wheel says how much larger, ⌥ and the wheel or [ and ] how wide, its button's arrow all of it. Its shape and its width are kept for every file; how much it enlarges was for what was looked at, and is twice again each time it comes out (`Magnifying`). Words are chosen under it as ever, and what is chosen and found shows in it. It is put together from squares drawn at its own size, kept on the shelf (`glass.rs`), so a move of the pointer draws no page.
- **Dark pages** are on in the dark appearance and off in the light one, and each is remembered by itself. A paint is changed as it is painted, its hue kept; a picture is left, a scan of a page is darkened.
- **A link** shows its address, or its page, in a tooltip. Only `http`, `https` and `mailto` open (`file::opens`).
- **The find** begins at the top of the view and shows what it has as it goes. A word typed on is looked for from where it was begun, unless the pages were scrolled since. Its card hangs over the pages and nothing moves as it comes and goes; while it is out the view goes its height past the first page's top (`RollAt::over`), so a match there is not under it. Closed, it leaves its match selected, and ⌘G and ⇧⌘G open it again and go on from the selection. In a file written anew the find is done again with nothing moved (`find_again`). Accents, ligatures, quotes, dashes and a word cut at a line's end are folded.
- **A bookmark** (⌘D) is a page's number kept with the file's place, and no change of the file. The pages with one stand first in the list of marks, which is there as soon as there is one.
- **Reading aloud** is in the right click's menu, for the words chosen, by the voice the person has the system speak with. On a Mac alone.
- **The place** in each file (page, how far down, size, turn, two pages, the list beside it) is written down a moment after the pages come to rest, for the 400 files last moved in.

## Marks

- **The tools** come out in the reader's own row, in place of its tools, by Mark Up (⇧⌘A), which stands at the row's left end, where no change of tools moves it; a second press puts them away. They are in Preview's order after the highlighter, which Preview has beside them: draw, shapes, text, sign, note, loupe, the part of a page, then how a line is drawn, its color and its fill, then how words are set. All of it is one row of icons in a window of 1280 points. The row is the same whatever is chosen, and what does nothing to it is pale. A highlight, an underline and a strikethrough go on the words chosen, or with none chosen stay in the hand and mark what a drag goes over, until put away; so does the pen. A note, words and a shape are each put once, and what was put is chosen.
- **A mark is an object**: chosen by a press on what is seen of it (a box with nothing in it answers at its line, never in its middle), carried, drawn to another size by its handles (⇧ keeps its shape), another color, ⌫, ⌘C, ⌘X and ⌘V, the arrows a point at a time and ten with ⇧. One over words is chosen by a press and never carried. Those a file came with are the same objects. What the file alone can draw (a stamp, a cloud) is carried and taken out, and its drawing kept.
- **A signature** is chosen from the card under its tool and stands in the middle of what is looked at, as large as one is written on such a page, upright as the page is read. It is a mark as any: carried, drawn larger in its own shape, colored, taken out, copied. The card has those kept, the last made first; one taken out stays in its place, pale, with an undo, until the card goes. A new one is drawn with the pointer, or with a finger on the trackpad, or lifted from a picture of one on paper, and goes on the page as it is done.
- **A part of a page** is chosen by a box, which its handles and a drag in it change. ⌘C or Copy takes it as a picture, Crop shows that part of the page alone, and Redact takes all that is under it out of the file.
- **What a mark says** is in a card beside it: out at a press on a note, or on a highlight that says something, away at the second. Words on the page are written where they stand, at a double click or ↩.
- **A form's fields** are filled in on the page whether or not the tools are out. ⇥ goes to the next. Nothing a form would calculate or check by itself is: that is a script in the file, and none is run. A form written a second time in XML loses that telling once it is filled in, since readers that know it show that one.
- **The pages** are turned, taken out, and others put in from the menu of a small page, and carried to another place by a drag. One saved from there as a file of its own has nothing of the others in it.
- **Several pages at once** (`picked.rs`) are chosen beside the pages and on the contact sheet: a press, ⌘ and a press, ⇧ and a press, ⌘A, or a box dragged from beside a page's picture. What is done to one of them is done to all as one step: carried, turned (⌘L and ⌘R too), ⌘C, ⌘X and ⌘V, ⌫, saved as a file, printed. They are known by their leaves, so they stay chosen where they go. A press on the pages themselves lets them go. The Export sheet asks for their numbers first.
- **Pages copied** are pasted in any PDF of the app, after those chosen or the page read. They are made a file of their own as they are pasted (`Base::apart`), so marks and fields not saved yet come along.
- **The contact sheet** (⌥⌘6) stands where the pages do. ⌘ and the wheel, a pinch, ⌘+ and the percent at the foot turn the size of its pictures; the arrows go from page to page, and ↩ or a second press opens one. What needs the pages, a find or a tool for marking, puts it away.
- **A loupe** is a mark: put by a press or drawn, carried, drawn to another size, and turned by the knob on its rim, 1.25 to 8 times.
- **Everything is one list of steps back**, saves among them: ⌘Z goes on past a save, and back to the beginning the file has nothing to save.
- **How the next mark looks** is how the last one was made to look, kept for every file (`Kit`, `state/pages.json`).

## Signatures

- **One form for all of them**: the outlines of the ink, each closed and all wound one way, filled by the nonzero rule. A pen's stroke is its way with a width that is less the faster it went, eased, set down lightly and run out where it was lifted in a hurry; the pointer's whole steps are evened out along it, and the point of a sharp turn is held. A picture's ink is told from its paper by how dark it is beside the brightest of what is round it, so a shadow over the sheet is paper; what comes in from the picture's edge and specks are not ink; and the line between the two is followed at the height where it crosses, never along the points.
- **In the file** it is a stamp named `Signature` whose drawing is those outlines and nothing else. They are read back out of that drawing (`look::outlines`), so one can be drawn larger and colored in another year, and what another program did to its box is followed. A stamp whose drawing is anything more is a stamp as any.
- **They are kept** in `signatures/` in the person's folder, a file each, for every app of the studio (`file_core::signatures`): the folder is the person's alone (0700), each file too (0600), and is written beside its place and renamed into it. A test and a probe have `ALKALINE_YOU` or a folder of the product's own. Nothing of one is printed, logged or sent.
- **The trackpad** (`sys::trackpad`) is taken by a monitor of the app's own events with the view told to take a finger's touches: the first finger draws, the pointer stands still out of sight, and every event is kept from the window until a key ends it. All of it comes back as the value is let go of, however that happens, and as the window is left. gpui is not changed for it.

## Redacting

A black box over words leaves the words in the file. A page redacted is made anew: it is drawn with nothing laid over it at 220 points an inch, the box is made black in that picture to the whole points round it, and the page becomes that picture, with its letters clear of the box over it unseen so that they are chosen and found as before (`redrawn.rs`). Its links, fields and marks clear of the box stay live. Those under it are taken out, with what a field held. The file is written whole, without the page it had and without the tree of its words for those who hear it. It can be taken back until the file is closed. What else the file says, its title, its headings, its other pages, is not looked through.

## How a change is shown and saved

- Everything done is `Edits`: which pages there are and what is on each that changed, and the fields filled in. A step back is the `Edits` before; two are told apart by what they share. Nothing else is state.
- **What is seen is what is saved.** At each change the file and what would be written after it are read as one new `Doc` off the main thread (`Doc::changed`), and drawn by the engine that draws everything. A page keeps its pictures and its words as long as it looks the same: each has a leaf, its name wherever it goes, and the change it was last drawn with (`Doc::leaves`), and those two are what a picture is kept by. A new drawing comes over the old one, never over nothing (`before`).
- **While a mark is in the hand** it is left out of its page (`How::hide`) and drawn over it: a line or a shape by the window, the rest as a picture of that mark alone (`How::only`).
- **A mark whose file does not say how it looks** is drawn here all the same, as other readers do (`How::dress`). That is for showing: a mark not touched is not written.
- **A save writes after what the file had when it was opened** and touches none of it: the objects that changed, and a table that names them (ISO 32000-2, 7.5.6). Saved again, the tail is replaced, so a day of saves leaves one. What others signed stays as valid as an addition leaves it. The whole file is written anew only where a page was taken out or redacted, which must not stay in the file unseen (the fields that stood on it go with what they held), where its tables are broken, where it changed on the disk and is written over, or under another name.
- **Every mark is written with its drawing**, in the page's own units with its box as bounds, so Preview, Acrobat, Chrome and Firefox show the same. Words are set in the faces every reader has (Helvetica, Times, Courier); a letter those lack is out of a face of the system's, which the file then carries cut down to the letters used.
- **A locked file** is opened by its password or its owner's, and what is added is locked with the same key. What its owner forbids, changing it, copying from it or printing it, is held to, and a card asks for the owner's password there and then: with it all is allowed, and nothing done meanwhile is lost (`owner.rs`). One certified against changes says so.
- **A lock is put on, or left off, as a file is exported** (`Base::apart`, `pdf_marks::locked`): AES of 256 bits, revision 6 (ISO 32000-2, 7.6), with a password to open, an owner's, and printing, copying and changes allowed or not. A password is written in one form of its letters (`pdf_marks::password`). Only the owner takes a lock off, which is what a file opened by the one password it has is.
- **A loupe is the page's own drawing again**, held to a circle and enlarged about its middle, with the marks before it, so every reader shows it as sharp as the page. It is written anew whenever anything on its page is, and from the page as it is then: a page redacted has nothing of the old one in its loupes.

## Rules

- **The file is never mapped.** A program that writes a PDF anew cuts it short first (LaTeX, at every run), and a mapping read past the end of its file stops the app with whatever was typed in other tabs. A file past `READ_WHOLE` is mapped from a clone with no name (`sys::snapshot`); where there can be none it is read.
- **A file written anew keeps its place and does not flash.** The old pages show until the new ones are drawn (`before`), and one half written is tried again while they stay.
- **Heights are `f64`.** A thousand pages at 1600% are past where an `f32` has a whole point left. The view's place is `Roll`, never a `ScrollHandle`, and the pages name themselves to the router with `name_own`.
- **A page has a size of its own** (`Layout::zoom`, out of `size::Scales`, which a Word document goes by too; `viewer.md`). Whatever turns a point of the view into a place on a page, or back, asks it by the page: the squares it is drawn in, words, links, fields, marks and their handles. `Layout::usual` is a page of the common size, for the percent and the zoom's steps alone; taken for a page, it is right in every file but a mixed one.
- **Two by two, each side is a room of its own** (`Layout::scales`), since the pages meet in the middle: by the widest pair, a page past its half was cut at the view's edge with nothing to scroll to it.
- **The shelf has room for all that is asked for** (`room_for`). With less, what was drawn ahead goes for what is drawn ahead and the drawing never ends. Check with the window at rest: it uses no more of the processor than any other file does.
- **What a stranger's file leads to ends in a refusal, never a panic**: every call of `Base` is guarded and off the main thread, and `pdf_marks/tests.rs` writes to files cut short, scrambled and turned round on themselves. A change that cannot be written is taken back and said, or it would be saved unseen.
- **A key a card of the reader's own hears is bound in its context** (`drops::CONTEXT`): the window has Escape for itself, and a listener for a key that is bound is never asked.
- **Curves through points go by how far apart those are** (`look::way`). With each handle a sixth of the way between the neighbors, whatever the step, a short step beside a long one swung out past it, and thinned strokes had loops (December 2026).
- **Nothing is appended to a file that is not the one that was opened** (`stands`): its time and its length are asked for first.
- **What is done to all the pages is looked up once for all of them**: a file may have ten thousand, and a leaf looked for in the list of them, or a page's own list of pages read, at each page was seconds (`Base::above` keeps what a list gives; `alike` is handed the leaf).
- **What a loupe shows is written once.** The marks under it are those that reach into what it shows, and each mark's drawing is one object however many loupes are over it. A thing on a page that is clear of the square being drawn is not read (`vendor/hayro-interpret`, 7).
- **Pages copied hold their own file alone once that is closed** (`picked::closed`), or one copied page held all of it.
- **A page is asked for by its leaf** (`Doc::place_of`) wherever something is kept over a change: a number is another page once one is moved.
- **What is asked for in a frame is touched in that frame** (`Shelf::get`, `Shelf::has`), which is what keeps it on the shelf and on the graphics card.
- **A picture let go of is dropped from the window too** (`drop_images`), after the frame, or the graphics card keeps it until the app quits.
- **The engine's panics stay on its threads.** Every call into it is in `catch_unwind`; a page it stops on is bare paper, and is not asked for again.
- **What is typed on a page stands on the line the file will have it on** (`FOOT` in `reader/over.rs`): the foot of a line in a file is by the letters' size, a window's by their face. In the ink they have, on the page as on a form.

## Traps

- macOS's allocator keeps the room of large pictures freed, and `malloc_zone_pressure_relief` gives none of it back. A file of large pictures shows a footprint several times what is live; `heap` tells the two apart.
- A field says it changed at a Return too, so the find compares the words before it begins anew (`find_typed`).
- `use super::*` in a test module of a file that has gpui's names brings in gpui's `test` macro, which does not end. Name what the test needs.
- **What stands on a page is read apart from the page** (`words::read`): the page's own words first, then those written on it. In one reading, a mark the engine stopped on took every word of the page with it, and a mark with a letter as large as the page took every press.

- **A letter with no word is still a letter** (`words::UNSAID`). A Chinese or Japanese file often embeds a face and says nothing of its words, and a program that marks a page may write it anew so: every letter of the page was dropped, and there was nothing on it to choose (December 2026). The face's collection says them (`vendor/hayro-interpret`), and one nobody can tell is chosen and marked as a sign of its own.
- An overlay is painted in the window's place of the view, which is last frame's: nothing painted so may depend on this frame's scroll but through `Reader::onto`.

## Beside Preview

What Preview does with a PDF and this does not, and why:

- **Sketch**, which makes a drawing the shape it is near: the shapes are a press away, and a drawing taken for another is a nuisance.
- **The shape that dims what is round it**: it is for pictures. The highlighter and a box do the same on a page.
- **A camera** for a signature, and drawing one on an iPhone: a photo of it is taken by the picture's way in.
- **A page dragged out to the Finder**: the toolkit hands files in and none out. The small page's menu saves it as a file.
- **Rotating by ⌘L and ⌘R** turns the view, kept with the file's place, where Preview turns the page in the file; a page is turned in the file on the contact sheet, with several chosen, or from its small page's menu.

## Measuring

`FILE_CORE_INK_TO=<file.svg> cargo test -p file-core as_ink_looks -- --ignored` puts a hand's writing down as a picture, to look at after a change to the pen.


`FILE_VIEW_PDFS=<file>:<file> cargo test -p file-view letters_of -- --ignored --nocapture` prints how many letters each page has here, to set beside another reader's; `FILE_CORE_PDF=<file> FILE_CORE_PDF_TO=<file> cargo test -p file-core marked_for_others -- --ignored` puts every kind of mark on a file for others to be asked what they see.


`<NAME>_TIMING` prints when the first pages were drawn and when they were sharp. `FILE_VIEW_PDF=<file> cargo test -p file-view how_long -- --ignored --nocapture` prints what opening, drawing a page small and in squares, a page full of loupes, locking the file, and reading all its words take.
