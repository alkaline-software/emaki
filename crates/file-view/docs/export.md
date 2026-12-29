# Export and print

About `crates/file-view/src/export.rs` and `export/`, `sheet/paint/on_paper.rs`, and `crates/file-core/src/export/`: a file made into another, the sheet that shows it first, and printing.

## What is offered

| A file | Is made into |
|---|---|
| Markdown | PDF, image, Word, web page |
| Quarto, R Markdown, LaTeX | the same, and Markdown |
| Typst | PDF and image as Typst sets it; Word, web page and Markdown as it reads in the window |
| A notebook | PDF, image, Word, web page, Markdown, and its code as a script |
| Code and plain text | PDF, web page |
| A Word document | PDF, images of pages, Word, RTF, ODT, web page, Markdown, plain text |
| A workbook | PDF, images of pages, Excel, CSV, web page, Markdown, JSON |
| A table that is a text, or Parquet | the same |
| A deck | PDF as slides, with notes, or 2, 3, 4, 6 or 9 on a page; images of slides; PowerPoint |
| A PDF | PDF of the pages chosen, images of pages, plain text |
| A web page | PDF, image, on a Mac |

- **A PDF is made into a PDF** too: some of its pages, or with another password or none. In every other kind what a file is already is left out (`forms`): a `.docx` is offered no Word and a `.csv` no CSV. That is Save As. An older kind is offered the kind of today, so a `.doc`, an `.rtf` and an `.odt` are offered Word, an `.xls` Excel and a `.ppt` PowerPoint.
- **Whatever makes a PDF can lock it** (Security, the last group): a password to open it, an owner's, and with that whether others may print, copy and change. They are put on as the file is written (`make::put`), so typing one makes nothing anew, and are never kept.
- **A deck has no web page and no text**: either loses what a slide is. A web page has no Word for the same reason.
- **Markdown keeps its pictures in a folder beside it**, `<name>_files`, as Quarto does. Every other form is one file, or a folder of images where there is more than one page.
- **A picture a text names by its place is named the same in the Markdown made of it**, so such a file reads right in the folder it came from.

## Rules

- **The file is never written.** Export takes what the pane holds, changes and all (`for_export` of a Word document, a sheet and a deck, the editor's words of the rest), and nothing goes back.
- **What shows is what is made.** The preview is read from the bytes that will be written, and never made a second way. A PDF is shown as itself. A `.docx`, an `.rtf`, an `.odt`, an `.xlsx` and a `.pptx` are read again by their engines and laid out, so what another program will be given is what is looked at. A web page is drawn by the system's web view. Markdown, CSV, JSON, a script and plain text show as they are written.
- **A page of Word's breaks where the window breaks it**: the PDF is written from the very layout on the screen (`WordPane`'s `layout()`), and is laid out anew only where changes are to be hidden or comments put beside the page. A sheet is painted by the rules the grid paints by (`SheetPane::look_of`), its columns as wide as the grid has them. A slide is written from what its drawing asks of its canvas (`deckcraft_render::record_slide`).
- **Words are words.** Every PDF has real text that can be selected and found, its faces cut down to the letters used, live links, and an outline where the file has headings. A slide is shapes and text; what a PDF has no words for, a blurred shadow, is a picture of that part alone.
- **Nothing is made on the main thread** but what the system's web view must do there. `make::begin` is asked for a `Step`, and what is left for the web view comes back as `Step::Page`.
- **Every work can be ended, and says how far it is** (`GoOn`). A newer asking ends the older one, and so does closing the sheet. Anything long asks it before each page.
- **A file is whole or not there**: written through `paths::write_atomic`, and a folder of images made under another name and then given its own. A name the panel did not ask about is never written over (`core::finished`).
- **A text cannot run Typst.** Its words go in as Typst strings (`quoted`, `words` in `set.rs`) and its formulas through MiTeX. The world the setter has (`Place`) holds the template, the pictures the text names and no more of the disk. A Typst file is the other way round, a program that is run: it reads what its own folder holds and what it names above it, never a hidden file, and packages only from Typst's own store on the machine. Neither has the network.
- **One bad part does not lose the text.** Where the whole does not set, each formula and picture is tried alone (`Bad`), and the one that failed is written as its source or its words.
- **On paper it is day.** Colors are the light appearance's in either appearance, and a web page is made in the light one: words a page draws light in the dark were white on white.
- **The time in a sheet's header is the time here.** The engine's own clock is Greenwich's.

## The sheet

⇧⌘E, the button beside Save in the tools' row, or the product's menu; pressed again it goes, as it does by Esc, Cancel and a press off it. A file with no Save, a PDF or a web page, has the button where Save would be. The pages stand at the left, with a press each way under them (← and →), and at the right the forms, each by the icon of the file it makes, then the choices, then Cancel, Print and Export (↩). In a window under 640 points the pages stand over the choices.

What a form has no use for is dimmed where it stands, so choosing a form moves nothing. The choices are those of the kind:

| Kind | Choices |
|---|---|
| A text | page size, orientation, margins; font, size; title, page numbers, contents, linked files |
| Code | page size, orientation, margins; size; line numbers, colors, file name, page numbers |
| Word | which pages, resolution; changes, comments |
| A workbook or a table | this sheet, all of them or what is selected; page size, orientation, scale, resolution; gridlines, headings, page numbers |
| A deck | layout, page size, which slides, resolution; hidden slides, page numbers |
| A PDF | which pages, resolution |
| A web page | page size, orientation, margins, resolution |

A workbook opens with what its own sheet says of printing and every other file plainly (`Viewer::how`): slides alone, upright, at 100%, all the pages, whatever the last file was made as. How one file is laid out is for that file: a deck exported with its speaker's notes had the next one offered with them, even where nothing had been exported (December 29, 2026). What is kept is the form each kind was made into, the paper and the resolution, once a file was made (`Kept::made`, in the product's own `Host::keep`); a sheet looked at and closed leaves nothing. The place offered is the folder the file is in; a text with no file of its own has the folder the last such text was put in. What a sheet says stays the sheet's: a choice made here is not written in the workbook. With all the sheets, each keeps its own setup but for what was chosen anew (`How::over`). Comments are off until asked for, since they make every page smaller to stand beside it. The paper is the one the person's region prints on until another is chosen.

While it works a thin line fills where the page's number stands, from a third of a second on; the pages of the last making stay until then. A failure says why in the same place, a Typst file's by its line. With the sheet gone, a file that takes longer to write or to set for the printer is said over the page's foot (`Viewer::making`). Once a file is written `ViewerEvent::Made` has the words and the file, and the product says them with a press that shows the file.

## Printing

⌘P or Print…: the PDF as the sheet would open, handed to the system's print panel (`sys::print_pdf`), which has the person's printers, pages and copies. From the sheet it is what the sheet shows, where that is pages. A PDF is printed as it is. Off a Mac the PDF opens in the system's viewer.

`<PRODUCT>_PRINT_TO=<path>` writes the PDF there and puts up no panel, for a script.

## How each is made

- **A text** (`file-core`, `export/set.rs`, `template.typ`): `pulldown-cmark`'s events walked into Typst, laid out by `typst` and written by `typst-pdf`. LaTeX and Typst are first read as the window reads them (`latex.rs`, `typst_doc.rs`), and Quarto's divs, columns, callouts and attributes are read by `divs.rs`. What the front matter says, its title, writers and date, stands over the words; a text with none has the file's name. `docx.rs` and `web.rs` write the same text by way of a small tree of blocks (`read.rs`), with a formula as a picture whose words are its LaTeX. `measures.rs` holds the sizes all three share.
- **Linked files** (`attach.rs`): what a text embeds or links to is set after it, once each, in the order it is first named: a PDF by its pages, a text as itself, any other file as the markdown it reads as. How a name is found is the product's (`Host::notes`, or `Wants::links` in its place), beside the file until it says otherwise. A text is read whatever it is written in (`coding::read`): plain UTF-8 was taken for no text, and no text a note links to was set after it (December 2026).
- **Code** (`export/code.rs`) by the window's own highlighter, a long line broken at a space and standing in from where it began.
- **A Word document** by `vendor/wordcraft-pdf`, **a deck** by `vendor/deckcraft-pdf`, each a copy whose `UPSTREAM.md` says what is changed. GridCraft's own writer is not used: it breaks, rounds and paints by rules of its own, and the sheet is painted by `on_paper.rs` here, on the pages GridCraft counts (`print::layouts`). Words that go on past the last column widen the page to where they end.
- **A web page** (`export/web.rs`) in a web view out of sight, which prints it to a file where it is for paper, or gives the whole of it as one page. WebKit cuts a page longer than 14,400 points, and the parts are put together again (`Made::draw`).
- **An image** from the PDF, by the reader's own rasterizer (`core::pages`). A picture of a whole text is one, up to some forty sheets of paper; a longer one goes on in the next (`PART`), as one picture of it all would be too small to read or too large to open. The screen takes no texture past 16,384 pixels, so a long one is shown in strips.

## What a product says

`Host::export` answers with `Wants`: how a linked file is found and read, whether linked files are set by default, and the faces a text may be set in. `file_core::export::carry` takes the font files a product carries, which it calls where it gives them to the window. The commands are `shortcuts::EXPORT` and `PRINT`, the actions `file_view::{Export, Print}`. A product whose head has the file's buttons draws `Viewer::export_button` where `acts` says `exports`.

A text of the product's own that is no file yet, a conversation, is exported in a viewer that shows no file: `Viewer::export_words`, with its title and its markdown. The sheet and the choices are those of a markdown file, with Markdown among the forms.

## Tried and dropped

- **A picture of each slide with invisible words over it**, as the engine's writer had it: 15 slides were tens of megabytes and soft when enlarged.
- **The preview of Word and the web page as the PDF would be**: the page looked at was not the file made.
- **`data:` pictures in Markdown**: one file, and no person could read or change it.

## Not done

A folder of files at once, a header and a footer of one's own, Mermaid (it prints as code), and a web page off a Mac.
