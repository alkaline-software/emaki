# Editors

Two editors share one text: the code editor's (`EditorState`, the toolkit's, vendored), which a save writes. The rendered editor (`live/`) hands each change to it at once, so the dot, undo across a switch and saving are the same either way. Each keeps its own history while the other shows; what was changed in the other is one step in it.

## The rendered editor

A note's editor, made to take in a whole file. A span's marks hide unless the caret is in them. What it does not draw itself is a **piece** (`pane/doc.rs`): the reading view drawn over the piece's lines, which opens to its source at a press. Pieces are a YAML header, a picture among words, HTML, a fenced div and a formula on lines of its own; in Quarto also any paragraph with a formula or a footnote, references, shortcodes and attributes. A piece may also be one thing that is never opened (`Stop::Whole`): a picture, a file or a card alone on its line (Pictures, frames and cards).
- **A formula among words is the editor's own** (`Reader::formula`, `live/layout.rs`), in every markdown but Quarto's: the no-break spaces its width takes stand in the line, and its picture is painted over them on the words' baseline, in their ink. With the caret by it, it is as it is written. A line with a tall one is as much taller. So a paragraph, an item, a cell or a heading with one in it has the links, the marks and the spelling of any other; drawn as a piece, as they were, `[[links]]` stood as typed and one in bold words was not drawn at all (December 2026). Setting one is off the window's thread, and what cannot be set stays as written (`doc_formulas`). A footnote's mark reads `[1]` the same way.

- **Formulas** are in every markdown file and in LaTeX and Typst (`has_formula`, `formula_blocks`). A dollar sign opens one by Pandoc's rule, so `$5 and $10` is two prices. A LaTeX or Typst paragraph is written as markdown by itself, so a macro of the preamble's is not known in it. MiTeX's table of commands names some symbols as Typst named them before 0.13 (`diff`, `angle.l`); `math::spec` gives them their names now, and the copy in `vendor/mitex` writes with the table it is given. One old name and Typst sets nothing of the formula.
- **Code among a LaTeX or Typst file's words** that the editor does not draw is hidden when it makes room or rules (`\noindent`, `#h(4pt)`, `TYPST_LAYOUT`) and shown as written, quiet, when it has words of its own (`\SI{14}{\hour}`, `#station("K1")`): hidden, they would go from the sentence.
- **GitHub's alerts** (`> [!NOTE]` and its kin) are drawn with the bar and the title in the kind's color (`markdown::alert_color`), the brackets hidden as a span's marks are. One with a title of its own (`> [!note] Title`, as Obsidian writes it) reads as the title, and is exported as the callout it is (`divs::titled`).
- A piece's height is known once it is laid out, and may change when its picture comes in: it asks for another frame with `request_animation_frame`. A `notify` while the window is drawn is dropped, and the picture stood over the words under it.
- Past 1 MB (`doc::most`) a file reads as it reads and is written raw. A library's notes are written in as they read whatever their length, up to 16 MB. A letter reads the whole text again, so what is done for each line and each piece at every key is done by a search and never by a walk from the start: a walk took 45 of 72 ms in a text of 1,800 formulas (December 2026). The step `bench=40` of a script prints what a letter, a flick and an opening cost.
- **A long document read so makes the blocks in the pane and no others** (`blocks.rs` in the toolkit's `text/`). It is laid out whole once and each block's place is kept. A block that changes height on its own (a picture, a fold) is made at every frame, and what a find, a copy or the headings need of the rest comes from the text. A new kind of block that holds something of its own (a scroll, a fold) keeps it in `NodeContext`, or it is lost out of sight.
- **A line wrapped over many rows is shaped where it is looked at** (`rows_near` in the toolkit's `element.rs`), so a file of one line opens as any other.

### Rules

- **Marks go round each block's own words** (`blocks::runs`, `marked`): put round a selection of several blocks as one, they mark nothing and show as written. What moves an item, joins two lines or puts a table or a picture in is in `editor/blocks.rs`, pure text, and tested there.
- **A line's height goes by its kind, never by what stands in it or beside it.** An empty line is a whole line, the caret on it or not, and is the room between two blocks. It was 0.6 of the words' size, one of a run of them, and the caret fell at the first letter typed (December 2026).
- **An item is drawn with the number it is written with** (Typst's `+` and LaTeX's `\item` have none and are counted), and the reading view shows the same (`BlockNode::ListItem::number` in the toolkit). Right under words a list opens at any number of up to three digits, where markdown opens one at 1 alone: the parser is handed a 1 of the same length (`mask_bare_marks`).
- **A number typed is let be, and what counted on goes on from it** (`blocks::renumbered`, by `Numbers`, what each item was and which one it counted on from), in the same step of undo as the change. An item that was not the next after the one over it began a count of its own, and keeps its number. While a number is typed over, the numbers from before it are what the list is put right by (`Editor::numbering`). ↩ gives the next number, or the same one in a list of three or more that all have it (`one_number`).
- **Format on save keeps the numbers** (`format::keep_numbers`): dprint counts a list from its first.
- **No mark is put on what is being composed** (`Editor::hush`, `composing_range` in the raw editor, `Over::composes` in a document).
- **An item goes in only under another** (`blocks::shifted`): with none over it a tab makes code of it, and a deeper numbered list has to open at 1. It goes as deep as what is there already: a tab under items set in by two spaces was two levels.
- **After a change only what is round it is read again** (`live/again.rs`): from the last empty line with a block's start at the margin under it, to the next such line, spliced into the reading there was. Whatever a change can reach further with (a definition, the header, a fence or a comment left open) has the text read whole. A new thing `markdown::read` finds has its place moved in `join` too, and `the_same_as_read_whole` holds the two alike over random changes of `again_sample.md`: put the new thing in that text. The pieces are looked for by stretches in the same way (`pieces_in`).
- **A block's first line is asked with `first_line_of`** (`markdown.rs`): in an item set in by a tab the parser's start is up to two bytes early, on the line before, and every item ⇥ made lost its bullet.
- **A piece that comes to be round the caret opens** (`set_pieces`), or the caret and what is typed are out of sight: a formula's last `$`, a line joined to one, an undo.
- **A table's row may be written with fewer cells than its head, or more.** One not written is written before the caret goes to it (`write_cell`), and what stands past the last column shows nowhere and is kept (`Sheet::read`).
- **Words written on the empty line under a table get a line between** (`blocks::under_table`), or they are its next row. A table or a picture put in stands on lines of its own, blank ones round it.
- **A table's widths under 100 dashes are read only where no hand would have written them so** (`rhythm::widths_of`), and what is written reads back (`Sheet::put`).
- **↩ on an empty line of a quote leaves an empty line under it**: words right under a quote are still the quote's.
- **A table changed by a handle or a menu brings the keyboard to the editor** (`keys_due`), or ⌘Z right after is heard by no one.
- **What an input method composes is one step of undo** (`input_range`, `Doc::unmake`): its letters are taken out with their step before the next come.
- **A piece is read alone**, so what it says of the rest of the file is written into its words first: a footnote's mark (`noted`).
- A selection that ends at the start of a line has nothing of that line (`selected_lines`), as a triple click's does.
- **Where the page goes is asked for with a `Seek` and done in one place** (`put_down`): the caret after a move or a letter, nothing while what is chosen is in sight after a change of its look or its undo, `sight::jump` for a match. What is painted moves in the same frame.
- **The line the eye is on stays where it stands** (`eye`): the caret's where it is in sight, else the first whole one. What comes over it (the marks ⌘A shows, a picture, a narrower window, a change on the disk, the find's card) moves the page by as much. A change of the text carries the line with it (`carried_line`).
- **A mark typed over a selection goes round it** (`surround`), and a tab over several lines of words does nothing: each took the words' place once. In a block of code ⇥, ⇧⇥ and ↩ are its language's (`code_tab`, `code_enter`).
- **A line is what is seen as one.** A `<br>` in a table's cell or among a paragraph's words ends a line as the text's own end does (`live/rows.rs`), and so does a wrap for ⌘←, ⌘→, ⌘⌫ and ⌘⌦ (`Editor::drawn_row`), as in the system's text, in a field, in Word and on a slide. Three clicks, ⌃K, ⌥↑ and ⌥↓ go by the `<br>`, ⌥← and ⌥→ stop at one, and what is copied as it reads has a line's end for it. Anything new that asks for a line's beginning or end asks `row_span` or `drawn_row`, never the text's line.
- **⌫ where a line's words begin takes its marks whole** (`blocks::marks_gone`), and under a table it goes into the last cell: with the empty line between gone, the words were a row.
- **Another app's words keep their looks where they are pasted in words** (`editor/formatted.rs`; `file_core::pasted` reads the HTML, and RTF is made HTML first): headings, marks, lists, tasks, quotes, code, tables, formulas and pictures at an address, written as a person would write them. In code, the header, a formula and a table's cell they are plain words, as from ⇧⌘V anywhere. What a page hides is left out: styles, scripts, words for a screen reader, line numbers, pictures a point wide. A text that is markdown already, a code editor's lines and words with no look come in as words (`pasted::formatted`). What was copied here is known by a mark on the clipboard and comes back letter for letter.
- **A copy has HTML beside its words** (`file_core::export::clip`, `looks.rs`), whole where it was cut: a mark begun before it, a table's head, a fence. Code alone has none. In a file too long to be written in as it reads, a copy is words.
- **What is pasted is read by where it falls** (`paste_as`, `Pane::paste_files`): an address on words is their link, a sheet's cells are a table, a picture is written where the product keeps such (`Notes::keep`), beside the file as `image.png` where it says nothing, and named there.
- **Lines move by what they are in** (`traded`): an item with what is under it past its neighbor, a paragraph past the next, a line of code within its fences, a table's row under its head.
- A word begun after a space is a step of undo of its own (`Doc::replace`), as in the raw editor.


## A still text

A file's top is drawn small, on a card that stands for it, by the editor's own reading, layout and rows: `live/editor/still.rs` is an element with no caret, no pointer and no keyboard, `pane/still.rs` what a product asks for (`top` off the window's thread, then `Sheet::new` and `Sheet::draw` with a size, a ground and the first picture). What the pane draws as a view of its own, a callout's formula, a block of HTML, is that view here too.

- Never draw a file's words small by any other way: a second setting is always a little unlike the first, and the two are seen side by side.
- **At another size or width a long text is laid out where it is looked at, and the rest after** (`Haste` in `live/layout.rs`; December 29, 2026). The lines in sight are right in the frame itself, the others are as tall as they are thought to be (`guess`), and each frame after lays out as many as a few milliseconds hold, those under the page first. What is in sight stands still meanwhile: the line the eye is on, or what is under the fingers, is held (`put_down_whole`), and a page at the text's foot goes back to where it was once there is as much text again (`short`). What asks for the whole at once (a print, a card's still) gives no `Haste`.
- **Many places of a text are found in one walk** (`Doc::places`), and `pos_of` is for one.
- The rooms round the words that are a number of points go down with them by `Look::k`; a new one in `layout.rs` is asked for through `Reader::by`, and one in a `paint_` function times `Over::k`.
- A language's grammar is made ready off the window's thread before a still text is colored (`grammar`), since a page of them would stop for each.

## Several carets

Both editors have them, with the same keys (`live/editor/many.rs`; the toolkit's `base/carets.rs`, `UPSTREAM.md` 169). ⌥ and a press puts a caret there or takes away the one there; ⌥⌘↑ and ⌥⌘↓ put one on the row over each or under it; ⌘D takes the word the caret is in and then, press by press, the next place it is; ⌘K ⌘D passes the last one over in the raw editor; ⇧⌘L takes them all; ⌥⇧ and a drag takes a column; ⌥↩ in the find takes every match, as the button at its end does. Escape goes back to one.

- **The main caret is the first**: the view follows it, the tools go by it and an input method composes at it. What is settled on goes to every caret, in one step of undo with the letters composed.
- What a key does is done at each and is one step of undo, which has the carets back. Letters typed one after another are one step however many carets there are.
- Carets that meet are one. Two selections that only touch are two.
- **Copy and Cut take a line for each**, and what is whose goes with the words (`pieces`), so a paste at as many carets gives each its own though one had several lines. Any other clipboard with as many lines as there are carets gives each a line. With nothing selected in the raw editor they take each caret's line, once.
- A word taken by a caret is looked for as a word of its own; words selected by hand are looked for anywhere. Both by their letters as they are written.
- **In rendered text a change is asked for and gathered** (`change_each`, `asks`): each caret's key runs against the text as it is, and all the changes are made at once (`gpui_base::input::together`), so the text is read again once. A new key that changes the text asks through `insert`, `replace_range`, `change` or `asks` before it touches `doc`, or it works at the main caret alone.
- The other carets are held for one main selection and one text (`Many::beside`). Whatever moves the one or changes the other and knows nothing of them lets them go, so nothing is done at a place that is stale.
- A piece another caret is in is open as it is written. A caret does not rest on a picture, a frame or a card, and goes past one. In a table's cell it types and erases; ⇥ and ↩ do nothing there, and neither do the commands of lines.
- ⌃⌘↑ and ⌃⌘↓ move what the main caret is in and let the others go; in the raw editor lines beside each other move as one (`at_each_caret`).
- There are 10,000 at most (`CARETS_MOST`).

## Links by name

`[[Name]]`, `[[Name#Heading]]`, `[[Name#Heading#Under]]`, `[[Name#^block]]` and `[[Name|words]]` (`file_core::notes`, `pane/links.rs`), in markdown and Quarto. The product answers where a name leads (`Host::notes`, the trait `Notes`), and without an answer it is looked for beside the file.

- **A file on its own has one as a link only where it leads to a file**, and any other `[[1]]` stands as it is written. In a library (`Notes::library`) every one is a link; one that leads nowhere is paler, and a press on it asks for its note to be made (`Asked::Make`).
- They are found in what markdown's parser left as words (`markdown::wiki_links`), and not by the parser's own option: with it on, `[[1]](address)` was no longer a link.
- A link by name has an address of its own in the spans, `[[Name#Part]]` with a `?` first where it leads nowhere (`wiki_of`), so everything that knows a link knows it. Whether it leads anywhere is in a row's key (`layout.rs`): found after the row was laid out, it changed no row.
- **Where names lead is asked off the window's thread** and kept until the product says its files changed (`notes_changed`) or the file is looked at again (`Pane::tick`). Until it is known the text shows as it did.
- As one is typed, a card under the caret has what it may lead to: the notes, for `![[` the files too, after a `#` the headings of that note and after `#^` its named blocks. ↑ ↓ go along it, ↩ and ⇥ take what is lit, Escape puts it away till the brackets are left. It is out in the rendered editor and in the raw one. A link come to that is written already says nothing until it is typed in.
- A block's name at its end (`words ^name`) is a mark in a library's notes, hidden while the caret is elsewhere, and is left out of a frame.
- One followed opens the file at its heading or its block (`part_go`), told by the heading's own words, by GitHub's address of them and by Pandoc's.

## Pictures, frames and cards

A picture, a file or a card alone on its line is one thing (`figure.rs`, `pane/things.rs`), in every markdown file that is not Quarto's, whose pictures have captions and numbers of their own. Written as `![words](src)`, `![[name]]`, or HTML any app reads: `<img src width>`, `<embed>`, `<a href data-card="small|medium|large">`, in a `<p align>` where it is placed.

| A file | Stands as |
|---|---|
| A picture | itself, its own size or the width asked, never past the words |
| Markdown, Quarto, LaTeX, Typst, a notebook, code, any text | its words, read only, up to 560 points and then scrolled |
| `![[Note#Heading]]`, `![[Note#^block]]` | that part alone |
| CSV, Parquet, a workbook | a table under its name, up to 200 rows and 40 columns |
| A PDF | its pages in the PDF reader, one showing whole; to be selected, copied, searched and zoomed, and not marked |
| A Word document, a deck | the pages Export would write, kept in the product's cache until the file is written again |
| A film or a sound | played there, on a Mac |
| `data-card`, a file or a page of the web | a card of its size (`figure/card.rs`), a page read once over the network and kept (`file_core::link_card`) |

- A press selects it, ringed; ⌫ and ⌦ take it out, ⌘C copies its line and a picture's pixels, ↩ opens a line under it, and **what is typed goes on a line under it**, since one letter would take the picture out. ↑ ↓ ← → stop at it (`live/editor/whole.rs`). One at the top of a file just opened is not ringed until the person goes to it (`Editor::fresh`).
- Its bar comes over its top with the pointer: the name (and where `Notes::renames` a new one, written over it on the same pixels, the file staying of its kind), a file's pages, left, center and right, its width against its own, View, and a menu. What has no room is left out from the left. Its edge takes a drag, and the line is written once, as it is let go.
- A line is written back as it was: markdown or the brackets while it is at the left and its own size, else HTML, with the file's place in it.
- **Its height goes by its line, its file's own measure and the room** (`Facts::tall`), known before it is drawn, so nothing moves as it comes in and one out of sight is not made.
- A double press, or a press as the text reads, opens a picture over the window (`lightbox.rs`), ← and → going to the text's others; a card opens what it leads to.
- A note in a frame frames nothing: a file in it is a card.
- **A frame's gestures are its own until it is at its end** (`scroll::Inner`), and then the page's.
- **The text's find goes through the pages in its frames too** (`pane/find_pages.rs`), each frame's after the words over it. A pattern is looked for in the words alone.
- A link's right click has Show As: whole, a card of three sizes, a link. One among words comes out onto a line of its own.
- A frame is a `Pane` (`Pane::framed`), so every kind shows as it does in a tab. It has no tools, keeps no place and is never written.
- **A line of HTML that is a picture or a card ends its block** (`markdown::lone_tags`, `notes::parts`), for the editor, the pieces and Export alike. Markdown runs a block that opens with a tag to the next blank line, and a heading right under a picture was HTML.
- **A key pressed in a field of a piece's is the field's** (`Editor::own`): the pieces stand inside the editor, and ⏎ in a picture's new name began a line in the text as well. An action of the editor's is bound through `own`.

## A note that writes itself down

`Page::saves` (`pane/itself.rs`): the text is written so long after the first change since the last writing, whole, by a file beside it and a rename; and as another file shows, and at `Pane::write_now`. What another program or device wrote meanwhile is joined with it, line by line and word by word within one line (`file_core::merge`), both kept where both wrote at one place, change by change, so the caret and what is selected stay by their words. It is no step of undo in the words as they read (`lines::Doc::take_foreign`), and nothing goes in or is written while an input method has letters in the making. A product whose files other devices write answers `Host::alone` (the file to itself while it is read and written), `Host::wrote` and `Host::began` (`file_core::together`: what the cloud put aside), and `Host::bring`. A note open in two windows is one text: what is typed in one is in the other at once. No formatter runs. `Page::capitals` gives a sentence its capital as it is typed (`live/editor/capitals.rs`); one deleted and typed small again stays small.

## The text as it is written, beside it

`Pane::set_beside` and `Pane::draw_written` (`pane/beside.rs`): the code editor of the same file in a place of the product's own. What is typed in either is in the other at once. The tools, the find and the keys are for the side last written in (`by_raw`).

## A notebook

A Jupyter notebook is written in as it reads through a text of its cells (`file_core::notebook`): words as they are, code fenced with its language in braces, `<!-- cell -->` where two cells of words meet, and `<!-- output name -->` under code that has run or is running. Each of those two lines is a piece that never opens (`Piece::stop`): a hairline, and what was printed with the number it ran by. What is typed goes into the JSON the raw side has (`doc_changed`), and so into its undo and the save.

- **A cell nothing was done to keeps its every byte**: the JSON is cut by the places of its parts and never written out whole. A notebook whose cells would not all be found again in its text is only read, as is one over `notebook::MOST`.
- **What a cell printed is found by its name, in all that was read since the file was opened** (`DocCanvas::printed`), so a cell taken out and brought back by an undo has it again. Its line erased, the cell has printed nothing and has no number.
- **⌃⌘↑ and ⌃⌘↓ move a line of code, and past the first or the last the cell** with what it printed (`notebook::moved`).
- **Nothing formats a notebook at a save**: its layout is Jupyter's.

### Its code run

`file_core::jupyter` starts a kernel and speaks to it, and `pane/running.rs` is the pane's part: which cell is at work, which wait, and what each prints. ⌘↩ runs the cell the caret is in, ⇧↩ runs it and goes on to the next, making one after the last. A cell has a run button beside its copy button, and the first tools of a notebook's row are Run, Run All, Interrupt, Restart and the kernel. In a cell of words ⌘↩ is the editor's own and ⇧↩ only goes on.

- **Nothing runs without a press.** Opening a notebook looks at no kernel; the first cell run starts one. The menu of kernels reads their folders as it drops.
- **A kernel is gone with its document and with the app.** `Kernel`'s drop asks it to end and ends it after a second and a half; the app's end kills every one (`end_all`). It is started as the head of a group of its own, so what it started goes with it. An app that is gone without a word leaves IPython to see so by itself (`JPY_PARENT_PID`).
- **It is spoken to in Jupyter's own messages over ZeroMQ's wire protocol**, both written here (`jupyter/wire.rs`), with no library and no Python of ours: any kernel that has a `kernel.json` will do. It listens on the machine's own loopback alone, each message is signed with a key made for it, and the file with that key is the person's alone (0600) and goes with it.
- **Kernels are looked for** in a virtual environment beside the notebook or over it, then where Jupyter looks (`JUPYTER_PATH`, the person's folder, the active environment, the system's). A plain `python` in a `kernel.json` is the one of the environment the file is in. One whose program is not there is not offered.
- **A cell at work is known by the name of its output's line**, which is put under its code at the press: what is typed meanwhile moves lines, and nothing on the page moves as the first words come. What it prints is held in the pane, gathered and drawn a dozen times a second at most (twice or so in a window that is not in use), and written into the notebook as the cell ends, as Jupyter writes it (`notebook::ran`). The end of a cell waits for no drawing: five hundred of them run as fast as the kernel takes them. What it printed the time before stands paler until then.
- **Where the number stands a point breathes between the brackets** while the cell is at work, and is still while it waits.
- **What a cell printed is read out of the notebook once** (`DocCanvas::drawn`), its pictures with it, and drawn from there till the notebook holds another of it. While a cell prints its own line alone is made anew (`redraw_printed`, `Editor::set_piece`): with sixty pictures in a notebook a key took a tenth of a second when every cell was read again.
- **A key goes over the JSON by the places of its parts** (`notebook::parts`) and reads no output: a picture is one string, passed over many letters at a time. Nothing that runs at a key or at a cell's end parses the whole notebook.
- **A cell that asks for something to be typed** (`input()`, `getpass`) has a field under it, its question before it. ↩ sends what is in it, and it stands there as printed, a secret as points. The field takes the keyboard where the person is in the notebook, and gives it back.
- **An error takes those that wait out of their row**, as Jupyter does. What a cell prints is kept to a megabyte, of a long text the first 400 lines and the last 100 are drawn, and of many things shown the first 100 and the last 20.
- **A terminal's colors are the window's own inks** (`notebook::Hue`): the nearest of six hues, since those a program picks are for a black ground.
- **An undo after a run takes out what was printed first**, and a redo puts it back: the line it stands on is part of the text.
- **Not here:** widgets show their words alone, and what a cell showed by a name (`display_id`) is shown anew only while that cell is at work.
- `FILE_CORE_KERNEL=<an environment>/share/jupyter cargo test -p file-core a_kernel_runs -- --ignored` runs a real one through all of it. A probe finds one through `JUPYTER_PATH`.

## LaTeX's commands

↩ after an item begins another, and on an empty last one leaves the list; ↩ in a section's words goes to the line under it; ⌫ where an item's or a section's words begin takes the whole command (`tex_enter`, `tex_erase`). An environment moves and is passed whole (`environment`).

## Code's colors

A language's colors are its grammar's, in the toolkit's highlighter's registry under the name `lang_for_path` gives its files. The toolkit carries some thirty (`tree-sitter-languages`); `look::install_languages` adds fourteen more from their crates (R, Julia, Haskell, Dart, Nix, Dockerfile, OCaml, PowerShell, Objective-C, XML, INI, HCL, MATLAB, Fortran), with the crate's queries or, where it has none, those in `src/queries/`. Every other language Helix has, some two hundred and forty, is fetched from the studio's standards as its grammar compiled to WebAssembly (`grammars.rs` in both crates, `grammar_packs.rs`), by the standards' `docs/grammars.md`.

- A file's language is `lang_for_path`'s: a whole name, then an extension, then a fetched language's names and extensions (`grammars::for_path`). An `.m` file is MATLAB's and `.mm` Objective-C's; an extension two fetched languages have is given to the likelier in `grammars::SHARED` (`.fs` is F#'s, `.cl` OpenCL's). In a fetched language's file names a star stands anywhere and capitals count: `BUILD.bazel` is Bazel's, `build.gradle` is not. A template with code in it (`.erb`, `.ejs`) has no language: as HTML it would be formatted as HTML on save.
- A fetched language that is here is compiled at launch on a thread of its own (`grammars::install_here`), so a code block of it in markdown is colored too. A file of one that is not here shows plain, with a pill at the code's corner (`grammar_pill`), over the code so nothing moves; its press fetches the pack, a line along the pill's foot as it comes, and every tab of the language is colored once it is here (`PaneEvent::Colored`).
- A fetched grammar is WebAssembly run by the toolkit's `tree-sitter-wasm` feature (`highlighter/wasm.rs`, `UPSTREAM.md` 97): every parser of the highlighter is made by `parser_for`, which gives one of such a language its own store of the runtime.
- A query that does not compile against its grammar leaves the code plain and nothing says so: `look::language_tests` holds every carried language to coloring a line of it, and `grammars::install` refuses a fetched one whose queries do not compile.
- `STUDIO_GRAMMARS` names another address for the packs, for a probe: `python3 -m http.server -d dist/grammars` in the standards' folder.

## Enter, pairs, comments and format on save

The code editor's editing is the studio's (`file_core::editing` and its table `editing/langs.rs`, line for line those of the template's core; the standards' `docs/grammars.md`, Editing). `crate::editing` hands it to the editor: the grammars' key of a language is the editor's, but C# (`c-sharp`) and Protocol Buffers (`protobuf`).

- **Enter** reads the language's indent query over the highlighter's tree (`set_next_line_indent`, `NewLine`, `UPSTREAM.md` 98). The toolkit hands the tree on only where it was parsed from the text as it is (`tree_now`): while a parse of the last edit is still to come, the words of the line decide. Between an open and its close the close goes down a line of its own and the caret stays on the line between. A language's query is compiled for its grammar once, on a thread, when its first editor is made (`editing::indent_query`); a grammar carried from its crate is often of another commit than Helix wrote the query for, and what it does not have is left out of the query (the app's `editing` tests hold every carried language to compiling).
- **Pairs**: the language's from the table, closed and stepped over by the toolkit's own rules (`AutoPairs`, VS Code's), which close only before a space or a close and step over only a close the editor put in.
- **Comments**: ⌘/ and the strip's Comment take the language's marks from the table (`editing::comment_marks`).
- **Format on save** (`file_core::format`): R by Air and TypeScript, JavaScript, JSON, Markdown and TOML by dprint, built in; the rest by the studio's programs (`editing::FORMATTERS`). A save that formats waits for its formatter on a thread and writes the file when it answers (`Pane::formatting`, `write_typed`); text typed meanwhile is written as it is, unformatted. The caret goes with the words it was in (`format::carry_caret`). A question's Save that closes the file waits for it too (`PaneEvent::Saved`). Settings looks for each program on a thread when Files is first drawn; where one is not on the machine its row has a pill in the formatter's name's place: Download, which fetches it from its own release as the standards' entries name it (`file_core::formatters`, `formatter_packs.rs`) into `~/.alkaline/formatters/`, shared by the studio's apps, or, for one that comes with other tools (Prettier, rustfmt, gofmt), its name opening the page that says how it is had. Its switch is off, pale and deaf while the program is not here (`switch_live`), since turned on it would leave the file as typed. The programs are looked for again as Files is shown and as the settings come to the front, so one installed from a terminal is found; a program that has come since the last look, fetched or installed, turns its languages on.

## What comes next

What comes next, in gray after the caret, from an AI of the person's, where the product has one and they turned it on (`suggest.rs`; the studio's is `crates/copilot`, its rules in its `README.md`). Every editor has it: code, markdown, Quarto, LaTeX, Typst and plain text, a Word document, a slide and its notes, a cell and its formula, a comment being written.

- Asked when typing has rested 300 ms after a letter or a new line, never after an erasure, a paste, an undo or a move. A selection, an input method composing, a text that cannot be written in, a table's cell as it reads, or a caret inside a word: none.
- ⇥ takes it whole, ⌘→ (Ctrl→ off a Mac) its next word, each one step of undo; Escape puts it away; ↩ is a new line. With none in sight each key is what it is without one. Letters it begins with go into it, and the rest stands.
- **Two ways to have it, both in `suggest.rs`.** An editor that lays its words out itself is a `Grays`: it says where the words may stand (`gray_place`), what is sent (`gray_near`) and which file it is, and asking, waiting, the letters typed into the words and putting them away are written once. A field of the toolkit's has the toolkit's inline completion: the raw editor by `Raw`, a plain field (a cell, a slide's notes, a comment) by `Field` and `set_suggester`.
- **How the words are drawn is each editor's own `ghost.rs`**: the rendered editor's by the toolkit's `Ghost`, a Word page's and a slide's by the engine that draws the rest of it, from a copy of the document with the words in it, so they have the run's own face, wrap as the paragraph wraps, and in a paragraph set from the left stand in the same places once they are in ink. The copy is seen and nothing else: the document, its count of changes, its undo, its drafts and what is saved never have it.
- **On a page and a slide what was typed stands where it stood**, in a paragraph of any alignment, a cell set by its middle, a box anchored by its foot. Words with more to them than the line has room for go on in rows of their own, and what is under them goes down, as in rendered text. Where the caret's line cannot stand so (a footer grows upwards), the words are cut to what the line has room for, and what is not seen is not taken.
- **What is sent of an Office file is text**: the paragraphs on both sides of the caret, a table's cells by tabs; a slide's words and those of the slides before it; of a workbook its sheet's name, the names over the columns and some rows round the cell. No name of a person's, no comment of another's, nothing of a workbook that opened with a password. The size a file may be is its words', which `gray_near` counts. `Near::lang` says in words what is being written (`a formula in an Excel sheet`), and `crates/copilot`'s `place.rs` tells by it how to go on.
- In a cell ⇥ takes the words where they are in sight and goes on to the next cell where they are not; ↩ is a cell's ↩. A cell with a figure in it asks nothing.
- **It is laid out, never laid over**: words after the caret go to its end, what is under it goes down by its rows, nothing over it moves. Its line is that much taller in the layout itself (`LineLayout::ghost_rows`, `make_room`), so a selection, a find's wash and the line numbers are where the words are.
- **It is for one place in one text**: the caret and the count of the text's changes it was made for are kept with it, and it is gone with either. A page or a slide scrolled lets it go too.
- **A key takes only what is in sight.** With the caret scrolled away ⇥ is a tab.

## The tools' row

`pane/bar.rs` says what the row holds, by `Pane::tool_set`, and `pane/tools.rs` does the work; `ribbon.rs` draws it (`viewer.md`). A tool the language has nothing for is left out (LaTeX has no lists here), and one with nothing to act on at the caret is pale. On raw prose a tool is run on a rendered editor held for it and the difference is put in the code editor (`Pane::make`), so one way of making a list serves both.

The first row is what a hand goes to most: of prose the headings, the marks, the lists, a table and a picture, each an icon alone; of code a comment and Tidy Up, the commands of a line, Find and Replace. Under it are the blocks of prose, and of code the next match and the bracket, folding, joining and sorting, and the two cases. An icon stands alone where it is known by itself; one that is not has its name (`named`). There are two rows at every width and in every language (`Ribbon::breaks`; LaTeX, with few tools, has one), so a tool added is looked at in a narrow window, in German and French as well.

What is put in on lines of its own is a `Block` (`live/editor/making.rs`): code, an equation, a rule, a callout (Quarto's `:::` in a `.qmd` or `.Rmd`, GitHub's `> [!NOTE]` elsewhere) and a footnote, whose mark goes after the word the caret is in and whose note goes after the last line, with the caret in it. Tidy Up is the formatter a save uses, run where the text stands and with no save (`Pane::form`); it is there for a language that has one, whether a save formats it or not.

## Keys

Sublime Text's on a Mac and off one (`sublime.rs`). In the rendered editor ⌥ goes and erases by the word and, up and down, by the paragraph, ⌘ by the line and the text, and ⇧ selects with each; off a Mac Ctrl does what ⌥ does. The raw editor has ⌥ up and down too. The commands of lines, those that put carets (Several carets), ⌘E and ⌘G are both editors' (`shortcuts::RENDERED`). A page down or up moves the page and the caret by as much. ⌃G goes to a line of the raw editor (`pane/line.rs`). A file that is read, with the keyboard in the pane and no caret, is moved by the arrows, Space, and the page keys (`pane/read_keys.rs`). In the raw editor Cut and Copy with nothing selected take the line, and Paste puts it over the caret's. Those a person may change are `shortcuts.rs`'s commands, kept in `config.json` as `app.shortcuts`. ⌘B is bold where the rendered editor has the keyboard and the sidebar elsewhere.

- **⌘K makes a link in rendered text**, as in Word: round the words selected or the word the caret is in, with the caret where the address goes; in a link, the address is selected. No chord that begins with ⌘K is bound there, chosen by hand or not: gpui holds the first key back a second to see whether more is coming. They stay in the raw editor. A product whose window has ⌘K for its own answers `Host::link_key` with false, and nothing at all is bound to it in rendered text.
- **⇧⌘V is Paste as Plain Text wherever there are words** (`viewer::PastePlain`), which Chrome, Google Docs and Slack have taught (the owner's decision, December 29, 2026).
- **⌥⌘S turns between Rendered and Raw**, S for the source. The keys other editors have for it are taken here (⌘/ a comment, ⌘E the find's words, ⇧⌘V the paste), and this one is no other command's in the studio's apps nor the system's.

## Spelling

### Which language

The text says (`file_core::tongue`; the owner's decision, December 29, 2026: a French file was red word for word, and choosing French made the next English one so). Automatic is the first of the choices and what one who chose nothing has.

- **By paragraph**, told by the system (`sys::tongue_of`). One that is short or doubtful is in the document's language, the one most of its letters are in, and a document too short to tell is in the system's.
- **A language there is no check for is named at the foot and marked nowhere.** The Latin words of a Chinese, Japanese or Korean text are checked in the language of its Latin paragraphs, else the person's.
- **American or British is told by the words only one of them has** (`check::sides_of_english`, by Harper's own dictionary): color and center against colour and centre. The side with more has the whole document, and the other side's words are marked in it. Organize says nothing, since many in Britain write it. Where the text shows neither, the first English among the Mac's languages decides, else its region. Another language with variants goes by the same rule.
- **A language chosen at the foot is that file's** and kept with its place (`Place::language`). Word and PowerPoint say theirs in the file, by the word; only words that say nothing are told.
- **What a paragraph said is kept** (`tongue::says`), so a pause in the typing tells what was typed and no more. It is done with the check, off the window's thread.
- `<PRODUCT>_LANGUAGES=en-AU,fr` has a probe told that the Mac is in those.

### The check

Every document that can be written in is checked: markdown, Quarto, LaTeX, Typst, plain text, Word and PowerPoint as they are written, and workbooks and other tables once it is asked for (`sheet.md`). A long stretch with no empty line is read in pieces (`check::pieces`), so a word written has its own piece read again. English is Harper's, other languages the system's checker's (`check.rs` in `file-core`), and a mark is a wavy line, red for a spelling and blue for grammar, with the corrections, Learn Spelling and Ignore on the right click. `proof.rs` holds what the panes share: the words learned and ignored, a block of text with its answers kept by what it says, the marks of a pane, and the menu.

- **Code is never checked.** In a format that is drawn, code is what is set in a monospaced face (`office_faces::monospaced`): a run, a paragraph or a cell. In plain text it is what the marks say: backticks and fences, a header, `\verb`, `\lstinline`, `verbatim`, Typst's raw text. A file of code is not checked at all. The code is blanked in a mask as long as the text (`Block`), so a place in one is a place in the other.
- **A line that goes on is one with the last.** The newlines within a paragraph are spaces in its text and its mask both, or the first word of a wrapped line is marked for having no capital.
- **A piece draws its own words** (a paragraph with a formula, a callout, a footnote), so its marks are handed to its text view as words (`mark_pieces`, the toolkit's `TextWaves`). A right click on one opens the piece at that word, and the menu is the lines' own.
- A text too long to be written in as it reads is not checked.
- **A check ends with its file** (`FileEditor::check`): what was read so far is kept, the rest is not read. Keep the task, never detach it.
- **F7 goes through them one after another**, in every kind of file that is checked (`parts/spell.rs`, `parts.md`).

## Rules

- **A turn from one side to the other keeps the caret, the undo and the place read** (`pane/turn.rs`): the caret's line, or the first with words in view, stands at the same height after it, by the middle of its first row. Turned back with nothing scrolled or typed in between, the first side stands exactly where it was (`Came`): by the line alone each turn went some way further off (December 2026). The rendered editor (`DocCanvas`) and the raw one are kept while the other shows; dropped at a turn, they took their undo with them. HTML, a notebook and a long document have no line to tell, and each side keeps its own scroll.
- **A change of the raw editor made here goes through `sublime::put`**, and its undo through `raw_history`: the view stays while any of what is chosen is in sight. `replace_bytes` alone sends it to the caret.
- **In a list or a quote of raw prose ↩, ⇥ and ⇧⇥ are the rendered editor's** (`raw_item`, `by_scratch`), numbers put right included.
- **No field of the pane's own stands in `sublime::CONTEXT`**: heard in the find's, ⌘↩ put a line in the file.
- **What is selected is carried in the code editor by the pane** (`take_up`, `carry`, `put_down` in `sublime.rs`), which hears the press before the toolkit does.
- **One card finds in every text** (`pane/find.rs`), the one every kind has (`widgets::find_card`), over the page and moving nothing: in the rendered editor, in the code editor through the toolkit's search session with its own panel left out (`set_search_apart`), and in what is only read. A turn to the other side takes the find along (`find_follow`). A web page's stands in a strip above the page, since the system draws the page over all of the window.
- **A find opened on the words it had goes nowhere** until they change or a step is asked for, in both editors (`find_on`, the toolkit's `SearchSession::on`).
- **What is written to the raw editor from elsewhere says where its caret goes** (`carry_edit`, `carry_caret`): a caret left at its byte is in other words after the change, and what is typed next goes there.
- **A side that is written in has the keyboard when it is turned to** (`focus_land`), of every kind, and not before the file is read.
- **A press that gives the keyboard to something inside the pane ends there** (`prevent_default`), or the pane, which the press goes on to, takes it.
- **A character is measured as it is laid out** (`TextSystem::layout_width`): Chinese in a monospace face takes two cells, and measured at its own width a line of it ran out of the pane.

## Taking the editor in a notes app

What a product with a library of notes answers and calls, on top of `viewer.md`'s table of what every product writes. `examples/notes.rs` is all of it over a small folder, and runs: `cargo run --locked -p file-view --example notes`.

1. **Say what the notes are.** Write a type that is `file_core::notes::Notes` (it may be asked from any thread) and give it from `Host::notes`:

   | Method | Answer |
   |---|---|
   | `library` | `true`: every `[[name]]` is a link, one that leads nowhere makes its note |
   | `find(from, name)` | the file a wikilink's name, a picture's source or a link's address leads to; the name has no heading in it, and may have `%20` and its like. Called for many names in a row, so answer from a list of the library kept in memory |
   | `offers(from, typed, frame)` | what `[[` may lead to, best first: `notes::ranked` puts a list in order. `frame` is `![[`, where files count too. Headings and blocks are not asked |
   | `keep(from, ext, bytes)` | a picture pasted, written where the assets are |
   | `bring(from, file)` | a file dropped or chosen, brought to the assets, or left where it is |
   | `reference(from, file)` | how it is written in the note; none for `![name](path)` and `[name](path)` |
   | `renames(file)` | whether its name in a bar takes another |
   | `at_hand(file)` | `false` for one not on the device yet: it is not waited for |

   Export finds what a note links to by the same answers (`Host::export`'s default); set `Wants::linked` there to have linked files set after the note, and `Wants::faces` for the faces offered.

2. **Say how a note reads and is written down**: `Host::page` with a `Page` (the widest the words are, the room round them, `saves`, `capitals`). It is asked at every drawing, so a changed setting needs only a notify. The sizes and the language of the spelling are `pane::Settings`, the faces `fonts::set`, as in every product. A face for Chinese, Japanese or Korean is the first of those behind the words'; on a Mac one the app carries is registered with the system too, since a run's fallback is found by name among those Core Text knows (Sekai's `fonts::carry_cjk`). The spacing of a note is the crate's (`live/rhythm.rs`, `Pane::doc_look`): headings of 1.7, 1.5, 1.25 and 1.125 of the words, every row's line 1.6 of its size, an empty line a whole line.

3. **Put the name over the words**: `Host::over_words` gives an element for the top of what the words scroll in, as wide as they are, made at each drawing. A field in it is the product's: it has its own focus, and a press in it has to stop there.

4. **Do what is asked** in `Host::asked`: `Make` (make the note, call `notes_changed`, open it), `Rename` (rename the file, write every link to it in the library's other notes, which only the product can, call `notes_changed`), `Choice` (one of `Host::choices`' own, for a file's menu: a tab, an assets card), `Written` (the note's text is on the disk now).

5. **Call back**: `notes_changed(cx)` whenever a file of the library came, went or moved. `Pane::moved(to)` for a note renamed or moved while it is open. `Pane::write_now(cx)` for every pane as the window loses the front, as a tab closes, before the library changes and before the app ends: it waits for nothing. Turning to another file does it by itself (`Viewer::show`). A note put in the trash: drop its pane without it.

6. **A pane a note, a viewer a window.** `Pane::open` for each tab, kept while the tab is; `Viewer::show` as one comes forward; `Viewer::draw` where the page goes and `Viewer::over` last. A note in a second window (a menu bar's) is a second `Pane` of the same path with a viewer of its own. `PaneEvent::Open(path)` is a link followed: `path` may be a note, an asset or a file outside the library. `drafts` still outlive a crash, and hold at most what is newer than the last writing.

7. **The source pane**: `pane.set_beside(true)` and `draw_written` in the product's own card beside the page, after `Viewer::draw` in the same render, since that is what brings the pane up to date. The product has the edge between them, its width and the motion.

8. **Files carried over the page**: `Pane::files_held(Some(position))` while they are over it (a line shows where they would come in, and the page goes by near an edge), `files_held(None)` as they leave, `files_dropped(files, position)` as they are let go. `Pane::put_files` puts files in at the caret, for an Insert of the product's.

9. **The keys** are `key_bindings()` and `shortcuts::bindings`, asked for after `file_view::install`, since `Host::link_key` says whose ⌘K is. In the rendered editor's context (`live::LIVE_CONTEXT`) are ⌘B, ⌘I, ⌘U, ⇧⌘X, ⇧⌘C, ⌘↩ and the moves; a key of the window's own that is the same is bound with no context, before them.

10. **The text from outside** (`pane/given.rs`), in a note that shows or one that waits in its tab, with no window:

    | Call | What it does |
    |---|---|
    | `text(cx)` | the text with what is typed and not yet written. None while the file is still being read |
    | `edit(edits, cx)` | stretches of `text`, by its bytes, put in the place of others: one step of undo, a change that writes itself down. A file's new name in the links to it, in the notes that are open; the rest are written on the disk |
    | `write(cx)` | `write_now` with the reason given back and nothing said. With `dirty`, what a tab, a window and the app ask before they close |
    | `let_changes_go(cx)` | for Close Without Saving: it is no longer `dirty`, writes nothing and leaves no draft, until it is typed in again |
    | `show_place(range, cx)` | a stretch of `text` in view and selected, a picture or a frame as the one thing it is. A note made in the same turn goes there once it is drawn, and not to where it was left |
    | `link_ask(cx)`, `put_link(&ask, words, href, window, cx)` | what a link's sheet is filled from (`live::LinkAsk`: the link the caret is in, or the words selected), and its answer in one step. None on a link by name, in code or a cell, over several lines. A window with no sheet has `make(Make::Link, …)`, which begins one in the words |

11. **The tools, drawn by the product.** `Host::draws_tools` true leaves the row out over a text of words, and the line under it; every other kind of file keeps its own. `Pane::here(cx)` is what the caret stands in (`live::Here`: a heading's level, bold and its like, the kind of list, a quote, `fixed` in code or a cell and `table` in a cell, `undo` and `redo`), and `Pane::make(live::Make::…, window, cx)` does one, a table and undo among them, to the side of the text that has the hand. The pane says `PaneEvent::Changed` and notifies as they change.

12. **Only read.** `Pane::set_reading(true, cx)` takes every change by hand away, with nothing marked and no tools on a picture's bar that change it; a task's box is still ticked. `Pane::reads` says so, for the name in `Host::over_words` too. `edit` goes on.

13. **The find is the pane's card**, one in every kind of file. `Pane::find_card(replace, window, cx)` for ⌘F and ⌥⌘F: out with the words selected in its field, and gone when asked again from there. `find_card_for(words, window, cx)` has it out for words of the product's, as from a search of the library, with the keyboard left where it is. `find_step(on, cx)` goes to the next and the one before, `find_card_out(cx)` says whether it is out, and `find_card_close(window, cx)` puts it away as another file comes to the front. What it says is of its own pane's text and no other.

    A product with a bar of its own drives it by words instead: `find_words(words, cx)` at each letter, `find_step(on, cx)`, `found(cx)` for how many and which (from 1, 0 for none yet), `find_ends(cx)`, which leaves the keyboard where it is. The pane's own card stays in, and Escape in the page goes on to the window. Asked of a note just opened, as from a search of the library, it goes to the first match once the note is drawn. Pages in frames are looked through too. It is for texts: a PDF only looked at has the reader's own find.

14. **A word learned or let be** by the product: `proof::learn(word, cx)` and `proof::ignore(kind, rule, words, cx)`. Every text in every window has its marks anew at once, whichever of them it was asked in.

15. **Another size in one window**: `Pane::set_size(Some((as it reads, as it is written)), cx)`, over the settings'. It is what 100% is there; the zoom is over it.

16. **The keyboard**: `focus_words(window, cx)` puts it in the words, once they are drawn where they are not yet; `keyboard(window, cx)` says which side has it (`pane::Side::Words`, `Written`), and `turn_hand(side, window, cx)` takes it to the other at the same place in the text.

17. **The sheet**: `Page::corners` where the product rounds the sheet the words are on (its ground and its fades keep them), `Page::ground` and `Page::written` for what the words and the text beside them stand on where it is not the sheet every file has, `Page::bar` for how far the scrollbar keeps from its ends, `Page::foot` for the room under the last line, where a press is the last line's. `Pane::set_covered(points, cx)` for what of the foot something floating covers: the caret keeps clear of it.

18. **What else is said** in `Host::asked`: `Joined`, as what another program wrote was joined with what was typed here, and `Pressed`, a press in the file. `Host::choices_here` gives the product's own choices for the menu of the words, after Select All, asked as `Choice` with the note as the file.

19. **A window of its own that goes** and comes again, as a menu bar's: `Pane::window_gone(cx)`. A pane let go of takes its pictures with it; one kept in a tab that is put away has `let_go(window, cx)`.

20. **A file that is only looked at** (`pane/looked.rs`): `Pane::look_at(path, …)` in place of `Pane::open`, for an asset's tab. Nothing in it changes, and it is read again as it is written. A PDF has the reader's row with what goes through its pages and makes them larger, its pages and outline beside them whatever `Host::navigation` says; a picture has its percent; no other kind has a row. A picture is whole or as large as `Viewer::zoom`, the wheel with ⌘ and a pinch make it, a PDF its pages without marks, a Word document and a deck the pages they print on, a workbook and a CSV tables of up to 2,000 rows, a film and a sound their player, code and any text what they are in a tab. Words and tables have the zoom they have in a tab.

A script's steps on the text are `Pane::step` (`where`, `sel`, `text`, `carets`, `caret=`, `cell=`, `table=`, `thing=`), beside `Viewer::step`.

What a finger has in the words, on an iPhone and an iPad, is in `touch.md`: the same editor, with the system's edit menu, loupe and keyboard.
