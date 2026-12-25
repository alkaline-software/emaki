# Word

A Word document has a pane of its own (`src/word.rs`): its pages as Word lays them out, a caret, a selection, typing. WordCraft's engine holds the document, and every change is one of its commands, run by its id (`WordPane::run`).

| File | What is in it |
|---|---|
| `src/word.rs` | the pages, the pointer, the keys, the zoom |
| `src/ribbon.rs` | the rows of tools, shared with Excel and PowerPoint: the pages' names, the rows, their inks and the menu at a row's end |
| `src/word/tools.rs` | the pages of tools: what each has, and the command each tool runs |
| `src/word/more.rs` | the tools in the rows under the first, and the Design and View pages |
| `src/word/ruler.rs` | the rulers over the pages and at their left: margins, indents, tab stops, by hand |
| `src/word/strip.rs` | the cards the tools drop, and the page, the words and the zoom at the first row's right end |
| `src/word/parts.rs` | what is not the body's text: headers and footers, links, the contents, equations, pictures and shapes taken by hand |
| `src/word/ask.rs` | what a tool asks for in a card of fields (`src/asking.rs`, shared): a link, a comment, a source, a caption, measures |
| `src/word/comments.rs` | a comment's card: reply, edit, resolve, delete |
| `src/word/maths.rs` | the cards of structures, symbols and ready-made equations, each drawn small |
| `src/word/side.rs` | the panel: the headings by their outline level, the pages drawn small |
| `src/word/find.rs` | find and replace, in the text and in the headers, footers, notes and boxes |
| `src/word/cells.rs` | cells selected as a block, and what is done to them |
| `src/word/clip.rs` | copying and pasting, in a document and from one to another |
| `src/word/rich.rs` | the clipboard's HTML and RTF, from other apps and for them |
| `src/word/hand.rs` | the pointer beside placing the caret: drags by words and paragraphs, the margin that chooses lines, a table's rows, columns and borders, and what is chosen carried elsewhere |
| `src/word/keys.rs` | a screen up or down, and a word in Chinese, Japanese and the like |
| `src/word/kept.rs` | what is in the file beside what is here: whether there is anything to save, and what an .odt or an .rtf has that is not read |
| `src/word/patch.rs` | a page's picture, and the rows of it a key changes |
| `src/word/emoji.rs` | the emoji, put on a page's picture |
| `src/word/menus.rs` | the menus, pictures, links |
| `src/office_ui.rs` | the strip's parts, shared with PowerPoint: buttons, lists, colors |
| `src/office_faces.rs` | Office's own faces where it is installed, and the ones that stand in for them |

## Rules

- **A page is a picture**, drawn again when the document changes or once its width has stood still. What is written draws only the rows it changes, put over the picture as it was (`patch.rs`): the list of what is on the page as it was is laid beside the list as it is. The picture stands on the screen's own pixels with the page's border over it; in the border it was pressed narrower, and soft. Only the pages in view and one either way are made, and the caret's page wherever it is, since the keys are heard through it. Every page's place is `tops`, a sum: nothing asks the window where a page is. A page out of sight is drawn again when it is scrolled to. The caret, the selection and what is found are drawn over it.
- **Where Office is installed its own faces are used**, read from inside it a family at a time as a document names it (`office_faces::bring`). A face's file is mapped and shared by the window and both engines; nothing reads one whole. The weights the machine lacks are added to a family it has: with one file of Microsoft YaHei in the person's fonts, its bold is Office's.
- **Elsewhere they have stand-ins of the same widths**: Carlito for Calibri, Caladea for Cambria. They are carried, so a line breaks and a column fits where its author saw it. `office_faces::read_in` gives them to the window and to the engines at the first Office document.
- **What is still not here has open faces drawn to its widths**, where the person has fetched them in Settings (`office_faces::look_alikes`, one table in `wordcraft_fonts::word::STAND_INS`): Aptos, Segoe UI, Candara, Corbel, Constantia, Consolas, Garamond and others. A face is sought in this order: this machine's own, Office's and Aptos from Microsoft, the document's (`embedded.rs`), then these, then what is near.
- **A Chinese, Japanese or Korean face that is not here** is set in one of its kind and its line is as tall as Word makes the line of the one named (`word::EAST_ASIAN`).
- **The first Chinese face loaded is the one for the app's language.** PingFang is one file with Hong Kong's first, whose marks stand in the middle of the line, so Hiragino Sans GB is loaded before it.
- **A command that panics does nothing.** It runs on the main thread, where a panic would take the app with it.
- Pages open at Fit Page (`viewer.md`). The width is the one most pages have: a landscape section's pages stand from the left and move sideways, and the rest stay in the middle at their size.
- **The words counted stand in one place at a time**: at the first row's right end while it has room, else in a tool of the Review page. Short of room, the count is the first to be left out.
- **The tools are in rows** (`docs/design.md`): the pages by name, the first tools of the one showing, and the rest under them, folded away at first. Home, Insert, Design, Layout, References, Review, View, and the thing the caret is in (a table, an equation, a header, a picture), which comes forward when the caret goes in and gives the last page back when it leaves. Most of what Word has is here; what the engine cannot save is left out.
- **The work of every tool is in the file.** The engine draws things it does not write: a watermark showed on the page and was gone when the file was opened again, so there is no tool for one. A new tool gets a line in `the_work_of_every_tool_is_in_the_file` (`tools.rs`), which runs it, saves, reads the file back and fails if nothing of it is there. `every_command_named_is_one_of_the_engines` finds an id misspelled, which would do nothing and say nothing.
- **A double press on a page's top or foot goes into its header or footer**, and a double press on the body, or Escape, comes out on the same page. The engine's `insert.editHeader` knows only the default header, and its `insert.closeHeader` goes to the document's start, so `enter_header` and `leave_header` are ours: they mind a first page's and an even page's own.
- **A command about a section runs from the page's body** (`act`): from inside a header the engine takes the wrong section.
- **An .odt or an .rtf is not written over with less than it had** (`kept::left_out`): the engine reads neither's headers, equations or boxes, nor an .odt's styles by name and its indents, so an .rtf with any, an .odt another program wrote, or a document with any written here, asks for another name. A reader that learns one of them takes it off that list.
- **What was not touched goes back as it was** (`wordcraft-docx`'s `kept.rs`): the styles, the theme, the lists and the settings are the file's own text, and only what was changed is the engine's.
- **From one cell to another the selection is a block of cells** (`cells.rs`), lit, deleted, formatted, copied and cut as one, as the table's tools take it. The engine's selection is a run of words, which takes in cells beside the block: a command that changes words goes through `WordPane::run`, never straight to the session.
- **A copy is known by its number** in the clipboard and kept with its document (`clip.rs`), as a deck's is: a picture's words are none, and another document has not this one's pictures, lists, styles or notes.
- **Cells pasted in a table go over its cells** (`paste_cells`), from the caret's on, with rows and columns made for those past its end; a spreadsheet's cells too. What is typed or pasted over a block of cells empties them and goes in the first (`clear_cells`).
- **A cell of a block is told by the columns of the grid it stands over** (`Cells::grid`), never by its number in its row, which a cell merged across puts out. A drag from inside a table to outside it takes the rows whole (`over_rows`), and a row taken whole is lit cell by cell.
- **A paragraph's end stays when its words are written over** (`keep_mark`): three presses choose the paragraph with its end, and a heading written anew ran into the text under it.
- **A copy goes out as HTML and RTF beside its words, and comes in as either** (`rich.rs`), HTML first and Office's own by its RTF, which has the pictures in it. Paste as Plain Text takes the words alone.
- **What is carried is moved in one step of undo** (`carried` in `hand.rs`): put in first and taken out after, with places counted from the story's end, which nothing before them changes.
- **A key is the document's only while the document has the keyboard.** The find's card is inside the pane, so what its fields let by reaches the pane's own `key`: Return there wrote a paragraph over the match. A key bound in `WORD_CONTEXT` asks too (`key_runs`).
- **A key the window has for another use is bound again in `WORD_CONTEXT`**: ⌘G, which the pane round this one has for its own find, ⇧⌘V and ⌥⌘G. Unbound here it is heard there, does nothing and says nothing.
- **Where the view goes is said by `View`** (`word.rs`). A command chooses its own in `run`; what knows better says so with `run_to`. A press moves nothing that is already in sight, a save and a file read again move nothing, and a page made another size by the zoom, the window or the panel is held by a point of a page (`held`), since the room between two pages does not grow with them.
- **The place the find stands on is orange and the others yellow**, the PDF reader's grounds, and the choice's color is not laid over it. What is found and what is chosen are measured on the pages in view alone (`body_in`): a word on every line of three hundred pages took half a second at each key.
- **One change accepted or rejected, the next is chosen.**
- **Undecided letters are settled by whatever else is done** (`settle_composing`): put back to before them, a press or a tool's work was undone with them.
- **A header made by going into it is no change till something is in it** (`kept::NewHeader`).
- **An emoji is a picture and has no outline**, so the engine's renderer leaves its room empty and `emoji.rs` puts it there.
- **Tab is bound** (`tab_key`): the toolkit has it for the next thing with the keyboard, so no `on_key_down` hears it. In an equation it goes to the next place, in a table to the next cell.
- **An input method's letters in an equation** are put back from the snapshot and the equation both: the engine's `edit_snapshot` leaves the equation being typed out.
- **Headings are Word's own**: a paragraph with an outline level, by its style or by itself. A document that only sets its titles large and bold has none, and its panel has the pages alone.
- **The panel's work is off the main thread**: the headings are read again once typing rests, and small pages are drawn one at a time, those in view first, with no spelling marks on them.
- **Spelling and grammar are the app's own** (`word/proof.rs`, `docs/editor.md`, Spelling). WordCraft's check stays off. Words in a monospaced face are code and are not checked. A line under turned words runs the way they do, and the header and footer are checked while they are written in.
- **A document's East Asian faces are found before it is laid out** (`office_faces::for_pages`): Word sets a character its face lacks in Microsoft YaHei and hangul in Batang, so those two are loaded where a named face lacks them. PingFang is shown as the file says; Word on a Mac does not know it and sets SimSun.

## Beside Word

Pages were compared with Word 16.118's own PDFs of documents made for it: what differs is in the engine, so its rules are in `vendor/wordcraft-layout/UPSTREAM.md`. Still apart by a line here and there: a face whose letters come from another (Chinese in MS Mincho, PingFang), where Word gives the line another height; and a paragraph squeezed to both margins where a mark hangs; and a border of art round a page, which is drawn as a single line.

- **The caret is one point wide at any zoom and as tall as the letter before it.** The line's height is for the selection.
- **The headers and footers are pale while the text is written in**, and the text while a header is (`side::Look`).
- **A tool that says how a paragraph is set reads it resolved** (`doc.styles.resolve_para`): its own properties are empty where a style or the document sets it.
- **Macros are kept and never run.** A `.docm` opens as any document does, with no question, and its project goes back into it as it was; so do a `.xlsm`'s and a `.pptm`'s. There is nothing here that runs one.
