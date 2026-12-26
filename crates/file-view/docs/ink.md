# Ink

The Draw page of Word, Excel and PowerPoint, and the ink drawn with it: `src/ink.rs` and `src/ink/`. It knows no kind of document. A view that shows pages, an `InkHost`, says where they lie in the window and what ink is on them, and takes each change as one step of its own history. `examples/ink_canvas.rs` is a whole host on two plain sheets of paper, and runs: `cargo run --locked -p file-view --example ink_canvas [-- <file of Office's>]`.

## What it has

| Part | What |
|---|---|
| Pens (`pens.rs`) | Pen, pencil and highlighter, each with a thickness, a color of Office's sixteen or any other, and for a pen one of Office's eight effects. The row is the person's, one for every kind of file, kept in the product's `state/ink.json`; at most twelve |
| Erasers | The whole stroke, the piece between what crosses it, and three sizes that take what they go over |
| Lasso | The strokes most of which are inside it, or the one a press is on; carried, drawn larger by eight handles, deleted |
| Ink to Shape (`shape.rs`) | Line, arrow, rectangle, ellipse, triangle, diamond, by geometry alone; strokes that touch are one shape, and what is none stays ink |
| Ink to Text (`words.rs`) | Read by Apple's Vision, on this Mac and nowhere else; off a Mac the tool is not there |
| Trackpad (`pad.rs`) | Draw with Trackpad, the same trackpad a PDF's signature is drawn on. A tablet's pen gives its pressure; a mouse and a trackpad draw one width, as Office writes theirs |
| InkML (`inkml.rs`) and the object round it (`part.rs`) | Read and written as Office does |

Ink to Math is not there: nothing on a Mac that a program may ask reads a formula (Vision had none of 80). There is no ruler, because Office for Mac has none.

## Taking it in, step by step

1. **Keep** an `ink: Ink` in the view (`Ink::default()`).
2. **Be an `InkHost`**, by the table under this one. The view is a `Ribbon` already.
3. **The page.** Add a page to the view's own and to `Ribbon::PAGES`, after Insert: `(Tab::Draw, ink::PAGE.0, ink::PAGE.1)`. In `sets`, `Tab::Draw => ink::sets(self, For::Word)` (or `Excel`, `PowerPoint`). In `breaks`, `Tab::Draw => &[]`: it is one row.
4. **Its menus.** Where a row chosen in a menu is answered, ask first: `if ink::chose(self, &id, window, cx) { return; }`. Its ids begin with `ink:`.
5. **Draw it.** `ink::layer(self, window, cx)` is a child of the element the pages stand in: absolute, over the pages and under whatever floats over them (the find's card, a menu, a scrollbar). Its `ink_sheets` are in the window's own coordinates.
6. **The pen's card.** `ink::card(self, cx)` gives the card and whether it is out. Draw it over the window with the view's other cards (the `Picker`). While it is out say `scrollers.over()`, so nothing under it scrolls.
7. **Keys.** First thing in the view's key listener: `if ink::key(self, e, window, cx) { cx.stop_propagation(); return; }`. Where Escape is an action of the view's, ask `ink::escape(self, cx)` there; it says false where there is nothing of its own to put away.
8. **Put the tool down** with `ink::hand::put_down(self, cx)` where another tool is taken, another page of tools is turned to, or the document stops being one that can be written in.
9. **Undo** is the view's own: `ink_step` makes one step of all it is given, and an undo brings the drawings back. Nothing is told to the ink; it sees at the next draw what is there.
10. **Read and save** the ink with the file (below).

### What a host answers

| `InkHost` | What it is |
|---|---|
| `ink`, `ink_mut` | the `Ink` kept |
| `ink_sheets() -> Vec<Sheet>` | every page in view: its number (`place`), where its upper left corner is in the window, how many points of the window one of the page's is, and the part of the window it shows in (`room`). A sheet with panes held still is one `Sheet` a pane, all with one `place`. Asked at every draw |
| `ink_drawings(place) -> Vec<Drawing>` | the ink of a page, the lowest first. Hand over what is kept: reading a part here would do it at every draw |
| `ink_step(did, changes, window, cx) -> Id` | make all the changes as one step of undo, and give the number of the drawing that was put, 0 for none. `did` says what the step was |
| `ink_shows(place, id) -> bool` | whether the view's own page draws this one. False by default, and then the ink is drawn here, over the page |
| `ink_ready(window, cx)` | a tool was taken: the keyboard goes to the pages, a caret or a selection goes |
| `ink_said(words, cx)` | a word for the person, as the view says others |
| `ink_lassoed(place, line, cx)` | a lasso was closed, for a view that chooses its own objects by it too |

| `Change` | What to do |
|---|---|
| `Put(drawing)` | a new ink object on `drawing.place`; keep the drawing with it and give it a number |
| `Set(drawing)` | the object of this place and number has these strokes now |
| `Drop(place, id)` | the object goes |
| `Shape(place, shaped)` | a shape of the document's own: `shaped.shape.preset()` in `shaped.frame`, turned `shaped.turn` degrees, its outline of `shaped.brush.color`, `shaped.brush.wide` points, no fill. A line goes from `ends[0]` to `ends[1]` (`flips()`), an arrow has its head at the second. A triangle's `adj` is `apex` × 100000 |
| `Words(place, words)` | a text box at `words.frame` with `words.text`, `words.size` points, `words.color` |

### What it may be asked

| Function | What |
|---|---|
| `ink::sets`, `ink::PAGE`, `ink::chose` | the page of tools, its icon and name, its menus' rows |
| `ink::layer`, `ink::card` | what is drawn |
| `ink::key`, `ink::escape` | the keys |
| `ink::hand::take`, `put_down`, `turn`, `turn_pad` | a tool taken or put down, drawing begun or ended, the trackpad |
| `ink::hand::delete`, `clear`, `to_shape`, `to_text` | what is chosen or a page's ink taken out, or made into something else |
| `Ink::tool`, `chosen`, `holds`, `on_trackpad` | what is in the hand, whether strokes are chosen, whether a drawing is half rubbed out or carried |
| `ink::inkml::open(text, frame, id, place)`, `write(&drawing)`, `extent(&frame)` | a part read into a drawing, a drawing as a part, how large its object is in EMU |
| `ink::part::written(&drawing)` | the part, the fallback picture as a PNG, and the box of each |
| `ink::part::word`, `slide`, `sheet` | the object's markup for a run of Word's, a slide's shapes, a sheet's anchor |
| `ink::part::held(xml)` | every ink object in a part's markup: where it stands in the text, its number and name, the relationships of its two parts, its box |
| `ink::part::refitted(xml, was, &written)` | an object's own markup for its drawing as it is now |
| `ink::paint::picture(strokes, scale)` | strokes as pixels, for a page, a thumbnail or a PDF the engine draws |

## In a file

- **Reading.** `held` finds the objects. Each names its ink by a relationship (`ink/ink1.xml` in the application's folder, `application/inkml+xml`, the relationship `INK_REL`), and `inkml::open` reads that with the object's box. In PowerPoint and Excel the box is on the slide or the sheet. In Word `held` gives the size alone: where it stands is what the engine's layout makes of the anchor, so the corner is the host's to add.
- **Saving one that was read and not touched**: nothing to do, its markup and its parts go back as they came. `inkml::write` gives the same text letter for letter for one carried or made larger as a whole, too: its place and size are the object's.
- **Saving one that changed**: `written`, then the two parts written over and `refitted` over the object's markup, with the box it had before. The names, the words for who cannot see it, the wrapping and the turning stay. In Excel the anchor's `from` and `to` are the host's to say anew.
- **Saving a new one**: `written`; the InkML and the PNG as two new parts with their relationships and the content type (`INK_TYPE`; `png` as a `Default`); then the markup. `word` goes in a `w:r` of its own (`<w:r><w:rPr><w:noProof/></w:rPr>…</w:r>`), `slide` before `</p:spTree>`, `sheet` in an `xdr:twoCellAnchor editAs="oneCell"` between its `xdr:to` and its `xdr:clientData`. Each says its own namespaces. `into` in the example does all of it for the three kinds.
- The `id` of an object is a number of its own in the file, and `Named::name` is "Ink 3".

## In each of the three

| | `place` | Where it stands |
|---|---|---|
| Word | the page | `Stands { from, origin }`: measure from what the anchor's paragraph and column are, with `origin` where those are on the page, or from the page itself (the default). A page's ink is anchored in a paragraph of that page |
| Excel | the sheet | points from the corner of A1; the anchor's cells by the columns' and rows' own sizes. Frozen panes are several `Sheet`s with one `place` |
| PowerPoint | the slide | points of the slide. A show and the thumbnails draw the picture |

Word's page has no lasso, no Ink to Text and no Ink to Shape, and Excel's neither of the two: Office for Mac has none there. What was drawn is chosen as an object with the tool put down, by the view's own handles for a picture; a drawing carried or sized so goes back in with `Drawing::fitted`.

## Rules

- **While a stroke is drawn the window is not.** What the hand does is painted again alone (`Window::paint_live`, `request_live_step`), at most once a frame of the display, and that wants the same number of things painted each time: `paint_hand` paints as many paths whatever they have grown to, and an effect one for each of its colors, there or not. A path left out, or one of no color, has the whole window drawn at every move. The example's `say` prints how often it was: a stroke of any length adds none.
- **The ground under the hand is painted.** gpui puts what is painted live back at the depth it had first. A stroke that grew over the page was under it until the layer had a ground as large as the page, too faint to be seen.
- **Ink at rest is a picture**, made off the main thread at the size it shows, and drawn as strokes until it is there. The two are one shape (`the_window_and_the_picture_have_one_shape`): a change to one is made in the other, or ink jumps as the pen is lifted.
- **A part that was read is changed in its text** (`Part::with`), never written anew: a trace nobody touched keeps its channels, its times and its notes, and so does all that means nothing here. A brush keeps the properties it does not know (`Brush::more`).
- **An object is as large as its strokes' points and one unit more**, and its ink goes past it by half the pen. The picture is as large as the ink. Read by the wrong one of the two, a drawing moves by half a pen at every save.
- **A stroke is part of the drawing before it** while the pen is in the hand and it is within 24 points of it, up to 400 strokes; else it is a drawing of its own. Each stroke is a step of undo either way.
- **Points are kept as fine as a file's units** (0.06 points of the screen) and joined by straight lines, since that is how Office draws them. `fitToCurve` in a part that was read is honored.
- **A highlighter is half seen through**, as PowerPoint's own PDF has it. The window cannot multiply colors, so words under it are paler than in Office; an engine that can draws it itself, and says so in `ink_shows`.
- **A pencil is its color at 86%**: Office's grain is a picture this has not, and is said in the file (`inkEffects`), so Office draws it. The eight effects are bands of colors after Office's.

## How well it reads

Measured in December 2026 on drawings and writing of other people.

| What | How well |
|---|---|
| Shapes, of Google's Quick, Draw! | circles 94%, squares 91%, triangles 86%, lines 88%; most of the rest is left as ink |
| Lines of English writing (IAM, 100) | 92% of the letters |
| Lines of Chinese writing (CASIA, 60) | 94% of the characters |
| One word alone (IAM, 91, short ones among them) | 55% of the words, 75% of the letters |

A short word alone is not seen by Vision, or is read upside down, so it is drawn for it several times in a line and what most of them were read as is taken (`said_most`); before that it was 43%. `drawings_of_people` and `writing_of_people` are the tests that measure it, given a folder.

macOS builds the reader for each app the first time that app asks for it, 25 seconds on this Mac, and keeps it from then on (well under a second). It is asked for as the lasso is taken on a page that has Ink to Text (`words::ready`), and what takes longer than a second says "Working on it…" through `ink_said`.

## Checking it

`INK_GO` has steps for the example, as `ONE_FILE_GO` has for `one_file` (the head of `examples/ink_canvas.rs`): `INK_GO="wait=800;tool=ink-pen-1;wait=200;draw=60,200 180,230 300,200;shot=/tmp/a.png;say;quit"`. `INK_LANG` is the language, `INK_FOR=word` or `excel` that page, `INK_HOME` where the pens are kept. `tool=ink-trackpad` takes the trackpad from whoever is at the Mac: not from a script.

`tests/files/ink/` has the ink object of a file Word, Excel and PowerPoint each saved, and Word's InkML, cut from the test files of two projects under Apache-2.0 (LilLeapo/rsWordParser, ChristopherVR/ooxml) and from a deck on GitHub; the machine's own markup, with nothing of a person's in it.
