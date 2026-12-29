# Word

A Word document has a pane of its own (`src/word.rs`): its pages as Word lays them out, a caret, a selection, typing. WordCraft's engine holds the document, and every change is one of its commands, run by its id (`WordPane::run`).

| File | What is in it |
|---|---|
| `src/word.rs` | the pages, the pointer, the keys, the zoom |
| `src/word/scale.rs` | how large each page is drawn, and where it stands |
| `src/ribbon.rs` | the rows of tools, shared with Excel and PowerPoint: the pages' names, the rows, their inks and the menu at a row's end |
| `src/word/tools.rs` | the pages of tools: what each has, and the command each tool runs |
| `src/word/more.rs` | the Design and View pages, a picture's, a shape's, a chart's and a diagram's, what Home has under its first row, and the libraries of bullets, numbers and lines |
| `src/word/ruler.rs` | the rulers over the pages and at their left: margins, indents, tab stops, by hand |
| `src/word/strip.rs` | the cards the tools drop, and what the foot says: the page, the words, the size and the language |
| `src/word/parts.rs` | what is not the body's text: headers and footers, links, the contents, equations, pictures and shapes taken by hand |
| `src/word/ask.rs` | what a tool asks for in a card of fields (`src/asking.rs`, shared): a link, a comment, a source, a caption, measures |
| `src/word/titles.rs` | a chart's title written over on its page |
| `src/word/comments.rs` | a comment's card: reply, edit in its own words, resolve, delete |
| `src/word/maths.rs` | the cards of structures, symbols and ready-made equations, each drawn small |
| `src/word/side.rs` | the panel: the headings by their outline level, the pages drawn small |
| `src/word/find.rs` | find and replace, in the text and in the headers, footers, notes and boxes |
| `src/word/cells.rs` | cells selected as a block, and what is done to them |
| `src/word/clip.rs` | copying and pasting, in a document and from one to another |
| `src/word/rich.rs` | the clipboard's HTML and RTF, from other apps and for them |
| `src/word/hand.rs` | the pointer beside placing the caret: drags by words and paragraphs, the margin that chooses lines, a table's rows, columns and borders, and what is chosen carried elsewhere |
| `src/word/shown.rs` | how changes are shown, and the press on a bar beside one |
| `src/word/borders.rs` | a table's borders by hand: which one is under the pointer, how far it can go, and the table made so |
| `src/word/keys.rs` | a screen up or down, and a word in Chinese, Japanese and the like |
| `src/word/kept.rs` | what is in the file beside what is here: whether there is anything to save, and what an .odt or an .rtf has that is not read |
| `src/word/ghost.rs` | what comes next, in gray after the caret (`editor.md`, What comes next) |
| `src/word/patch.rs` | a page's picture, and the rows of it a key changes |
| `src/word/emoji.rs` | the emoji, put on a page's picture |
| `src/word/menus.rs` | the menus, pictures, links |
| `src/word/own.rs` | the commands that are ours, beside the engine's or in their place (`own::session`) |
| `src/word/mail.rs`, `merge.rs` | the Mailings page, and what a merge makes of its fields and its list |
| `src/word/shapes.rs` | every shape Word has, its yellow dots |
| `src/word/several.rs` | drawings chosen together: lined up, put in order, grouped, named, hidden |
| `src/word/pens.rs`, `looks.rs` | a table drawn by hand, the eraser, the styles of borders; Word's 103 table styles |
| `src/word/frames.rs` | text frames and drop caps: put in, set, moved by hand, taken off |
| `src/word/watermark.rs`, `covers.rs`, `heads.rs`, `little.rs` | watermarks, cover pages, headers and footers ready to take, and what a card offers drawn small |
| `src/word/ink.rs` | the ink of the pages, handed to `src/ink/` |
| `src/word/things.rs` | the shared parts (`docs/parts.md`) in a document: icons, diagrams, 3D models, a background taken out, other words, what is hard for some to read |
| `src/word/views.rs`, `split.rs` | the ways a document is seen (Web Layout, Outline, Draft, many pages, gridlines), two views of it, and Focus |
| `src/word/tray.rs`, `aids.rs`, `aloud.rs`, `bits.rs` | the panel at the right and its lists (drawings, recipients, changes), the word in hand and hyphens by hand, reading aloud, AutoText and Number |
| `src/word/cases.rs`, `both.rs` | the table of authorities; compare, combine and a file put in |
| `src/office_ui.rs` | the strip's parts, shared with PowerPoint: buttons, lists, colors |
| `src/office_faces.rs` | Office's own faces where it is installed, and the ones that stand in for them (Faces, below) |
| `src/embedded.rs`, `mtx.rs` | the faces a document or a deck carries, and those packed with MicroType Express |

## Rules

- **A page is a picture**, drawn again when the document changes or once its width has stood still. What is written draws only the rows it changes, put over the picture as it was (`patch.rs`): the list of what is on the page as it was is laid beside the list as it is. The picture stands on the screen's own pixels with the page's border over it; in the border it was pressed narrower, and soft. Only the pages in view and one either way are made, and the caret's page wherever it is, since the keys are heard through it. Every page's place is `Scale::tops`, a sum: nothing asks the window where a page is. A page out of sight is drawn again when it is scrolled to. The caret, the selection and what is found are drawn over it.
- **Where Office is installed its own faces are used**, read from inside it a family at a time as a document names it (`office_faces::bring`). A face's file is mapped and shared by the window and both engines; nothing reads one whole. The weights the machine lacks are added to a family it has: with one file of Microsoft YaHei in the person's fonts, its bold is Office's.
- **Elsewhere they have stand-ins of the same widths**: Carlito for Calibri, Caladea for Cambria. They are carried, so a line breaks and a column fits where its author saw it. `office_faces::read_in` gives them to the window and to the engines at the first Office document. Caladea is ChromeOS's own 1.002: the 1.001 of Google Fonts was drawn anew with other widths, and nearly every line of a document in Cambria broke elsewhere in it (found December 28, 2026).
- **What is still not here has open faces drawn to its widths**, where the person has fetched them in Settings (`office_faces::look_alikes`, one table in `wordcraft_fonts::word::STAND_INS`): Aptos, Segoe UI, Candara, Corbel, Constantia, Consolas, Garamond and others. A face is sought in this order: this machine's own, Office's and Aptos from Microsoft, the document's (`embedded.rs`), then these, then what is near.
- **A Chinese, Japanese or Korean face that is not here** is set in one of its kind and its line is as tall as Word makes the line of the one named (`word::EAST_ASIAN`).
- **The first Chinese face loaded is the one for the app's language.** PingFang is one file with Hong Kong's first, whose marks stand in the middle of the line, so Hiragino Sans GB is loaded before it.
- **A command that panics does nothing.** It runs on the main thread, where a panic would take the app with it.
- **A document is laid out on the thread that reads it** (`Opened::laid`), so the pane finds its pages made. What is made there has the machine's faces (`office_faces::engines_ready`), and `reload` takes the document alone.
- **Only the pages in view are drawn in a frame.** Those within half a screen are drawn ahead on another thread, one after the other (`draw_ahead`, `patch::Ahead`), while nobody writes: a page's picture takes as long as a frame has.
- **A page has a scale of its own** (`scale.rs`). Pages open at Fit Page (`viewer.md`), and its width is the one most pages have. At the three fits every page is whole in the width of the room: a landscape page wider than it is drawn just small enough, and the rest keep their size. In a narrow pane such a page ran off the right edge (December 2026). At a size chosen by hand every page has that size, and one wider than the room is gone to sideways. A pinch from a fit takes the wide pages to the size of the rest over a moment, about the pointer. The sum is `size::Scales`, which a PDF goes by too.
- **Whatever turns a point of the window into a place of a page, or back, asks by the page** (`Scale::of`, `zoom_on`): the caret, a press, a handle, the ruler, a jump. `Scale::usual` is the size of a page as wide as most are, for the percent and the zoom's steps alone. A new use that takes it for a page is right in every document but a mixed one.
- **All pages have one middle**, the widest one's as it is drawn, and the tools stand over it (`Scale::left`, `aside`).
- **The words counted stand at the foot**, and a press on them drops the rest of the count, as Word Count on the Review page does. Each Chinese and Japanese character is a word, as Word counts them.
- **The tools are in rows** (`docs/design.md`): the pages by name, the first tools of the one showing, and the rest under them, folded away at first. Home, Insert, Design, Layout, References, Review, View, and the thing the caret is in (a table, an equation, a header, a picture), which comes forward when the caret goes in and gives the last page back when it leaves. What each holds is under Beside Word's ribbon.
- **The work of every tool is in the file.** The engine draws things it does not write: its own watermark showed on the page and was gone when the file was opened again, and ours is written as Word writes one (`own.rs`). A new tool gets a line in `the_work_of_every_tool_is_in_the_file` (`tools.rs`), which runs it, saves, reads the file back and fails if nothing of it is there. `every_command_named_is_one_of_the_engines` finds an id misspelled, which would do nothing and say nothing. What a command is given can be refused as quietly: the middle three of a cell's nine places were, under names the engine has for a page's. The script step `tools=try` runs every tool and every row of every menu here on a copy and prints what the engine refuses; it is run in the text, a table, a picture, a shape, a chart, a diagram, an equation and a header after a change to the tools.
- **A double press on a page's top or foot goes into its header or footer**, and a double press on the body, or Escape, comes out on the same page. The engine's `insert.editHeader` knows only the default header, and its `insert.closeHeader` goes to the document's start, so `enter_header` and `leave_header` are ours: they mind a first page's and an even page's own.
- **A command about a section runs from the page's body** (`act`): from inside a header the engine takes the wrong section.
- **An .odt or an .rtf is not written over with less than it had** (`kept::left_out`): the engine reads neither's headers, equations or boxes, nor an .odt's styles by name and its indents, so an .rtf with any, an .odt another program wrote, or a document with any written here, asks for another name. A reader that learns one of them takes it off that list.
- **How changes are shown is one of three** (`word/shown.rs`): all of them marked, Simple Markup, or nothing said. Simple Markup is the document laid out as without them, with a red bar beside every line that has a change, one that only lost words too (`changed_lines` in `vendor/wordcraft-layout`), and its comments shaded. A press on a bar goes from one of the first two to the other. It is the window's alone and is not written in the file.
- **A table's border stays where it is let go** (`borders.rs`), in one step of undo, and in the file. The line under the hand stops where the border has to: a column is as wide as its longest word, and the columns under a merged cell as wide together as what is in it. A drag that leaves the table as it stood is no change (`moved` puts the document back, its mark for saving too). The engine's own `table.resizeDrag` is not used: it goes past what the words need, which the layout then takes from every other column, and beside a cell merged down it takes the wrong row.
- **What was not touched goes back as it was** (`wordcraft-docx`'s `kept.rs`): the styles, the theme, the lists and the settings are the file's own text, and only what was changed is the engine's.
- **From one cell to another the selection is a block of cells** (`cells.rs`), lit, deleted, formatted, copied and cut as one, as the table's tools take it. The engine's selection is a run of words, which takes in cells beside the block: a command that changes words goes through `WordPane::run`, never straight to the session.
- **A copy is known by its number** in the clipboard and kept with its document (`clip.rs`), as a deck's is: a picture's words are none, and another document has not this one's pictures, lists, styles or notes.
- **Cells pasted in a table go over its cells** (`paste_cells`), from the caret's on, with rows and columns made for those past its end; a spreadsheet's cells too. What is typed or pasted over a block of cells empties them and goes in the first (`clear_cells`).
- **A cell of a block is told by the columns of the grid it stands over** (`Cells::grid`), never by its number in its row, which a cell merged across puts out. A drag from inside a table to outside it takes the rows whole (`over_rows`), and a row taken whole is lit cell by cell.
- **A paragraph's end stays when its words are written over** (`keep_mark`): three presses choose the paragraph with its end, and a heading written anew ran into the text under it.
- **A copy goes out as HTML and RTF beside its words, and comes in as either** (`rich.rs`), HTML first and Office's own by its RTF, which has the pictures in it. Paste as Plain Text takes the words alone.
- **What is carried is moved in one step of undo** (`carried` in `hand.rs`): put in first and taken out after, with places counted from the story's end, which nothing before them changes.
- **A key is the document's only while the document has the keyboard.** The find's card is inside the pane, so what its fields let by reaches the pane's own `key`: Return there wrote a paragraph over the match. A key bound in `WORD_CONTEXT` asks too (`key_runs`).
- **A key the window has for another use is bound again in `WORD_CONTEXT`**: ⌘G, which the pane round this one has for its own find, and ⌥⌘G. Unbound here it is heard there, does nothing and says nothing.
- **Where the view goes is said by `View`** (`word.rs`). A command chooses its own in `run`; what knows better says so with `run_to`. A press moves nothing that is already in sight, a save and a file read again move nothing, and a page made another size by the zoom, the window or the panel is held by a point of a page (`Scale::held`), since the room between two pages does not grow with them.
- **With gray words on it a page is laid out twice**: `real` in `render` is the document's own, which everything asks (`Session::layout`), and `layout` is the pages as they are seen (`WordPane::seen`). What is measured on the first and painted on the second goes through `Seen::boxes` and `Seen::line`, and a point of the window comes back through `under_gray` in `page_at`. The second layout is four milliseconds for three hundred pages, once for each change of the words.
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
- **A drawing keeps what the model has no field for** (`Float::kept` in `wordcraft-doc`): its fill of several colors, its dashes, its frame, the room round its text, its link are the file's own markup, and only what was changed is written anew. An outline is known by its name in the file (`ShapeExtra::preset`), and the kind beside it is the engine's nearest.
- **A merge is written for every Word to read.** A field's name has Word's line where the column has a space, or Word finds no such column. Address Block and Greeting Line are put in as a field for each part, since Word for Mac fills its own one of each with an error; one in a file is read all the same. The list, how it is asked for and who is shown are the document's, and Word merges the letter from them.
- **A new recipient is in the list once their card is done with** (`person_is`): until then it is one past the last, and nothing of it is in the list's file.
- **Showing a recipient is no step of undo** (`show_people`), and after an undo the fields are shown again as they are to be.
- **A list written for a merge has no end after its last line**: Word takes one for a recipient more.
- **What is taken from another document is changed to this one's numbers and names** (`both::taken`): pictures, notes, lists, comments, changes and styles. The engine's compare and Text from File put blocks in with the other's.
- **Of two views the pane works on one** (`split.rs`): a press in the other changes the two about first, their offsets and the places of their pages, and the scroller the file's pane has stays the same.
- **A document's East Asian faces are found before it is laid out** (`office_faces::for_pages`): Word sets a character its face lacks in Microsoft YaHei and hangul in Batang, so those two are loaded where a named face lacks them. PingFang is shown as the file says; Word on a Mac does not know it and sets SimSun.
- **A thing of the shared parts goes in through a document of its own** (`things::object`): it is written there as a file and read again, and what is read is taken over (`both::taken`). What stands in the pages is then what a file opened again has.
- **A diagram made here has no definitions in the file** (`things::thin`): Word draws one by the definition the file has, and the studio's are short ones, so every layout came out in Word as boxes in a row. With none Word uses its own by the name in the data, and what Office wrote is kept. `diagram_of` lends the studio's while one is read.
- **A diagram or a model is drawn again for a new size** in the size's own step of undo (`relaid`).
- **The words that ask for a diagram's own are the window's alone** (`things::unasked`), and never on paper.
- **A text frame is its paragraphs' own** (`frames.rs`, `w:framePr`): paragraphs that follow each other with the same frame are in one. The caret in it shows its edge; a press inside is for the words, on the edge it is carried, on a corner drawn to a size. Carried to another page it goes to the text there when it stands by the text.
- **A drop cap is made by Word's own measure** (`frames::cap`): its ink from the top of the first line's letters to the foot of the last line. `tests/files/frames` has a file for each kind of frame and where Word put every line of it.
- **A chart's title, a drawing's name and a comment are written over where they are read** (`word/titles.rs`, `Tray` and `Said`), and nothing is asked in a card. While a title is written the pages are drawn from a copy of the document with it in, laid out as the document is: a chart is as large with a title as without.

## Beside Word's ribbon

A page holds what Word for Mac's page of the same name does and the engine can save, no more. The tools reached for most come first, since they are the one row while the rest is folded, and a page's rows come out about as long as each other. What Word keeps in a box of its own is a menu here, with what is so now ticked.

| Page | What it has, in its order |
|---|---|
| Insert | what is put in (a table, a picture, a shape, a chart, a diagram, an icon, a 3D model), links and comments, headers and page numbers, boxes and words, equations and symbols, places and files, pages |
| Draw | the pens, the erasers and the trackpad (`docs/ink.md`); nothing else, as in Word |
| Design | the document's theme, styles, colors, faces and spacing; the page's color and border, which goes round every page as Word's does; the watermark |
| Layout | the paper; the paragraph and where its lines may part (Pagination, Word's Line and Page Breaks); line numbers, hyphens, the way words run |
| References | the contents, notes, captions, citations, the index, the table of authorities |
| Mailings | envelopes and labels; the merge begun, its list; the fields, the rules, how it reads for each, the letters made |
| Review | comments, changes, what of them is shown and all of them in a panel, two documents compared or combined, the language, the count, other words, reading aloud, what is hard to read for some, the spelling gone through, the words in another language; who may write |
| View | what stands round the page, how large it is, two views of it, and the way it is seen; an outline has a page of its own |
| Table | Word's Table Design and Layout in one row of icons: rows and columns, cells joined and parted, how it looks, how words and cells lie, sorting and sums, its properties |
| Picture, Graphic, 3D Model, Shape, Chart, Diagram, Ink | what is its own, by name; then `arrange`, the same icons for all of them: how words go round it, its place, its turn, its size |
| Frame | how words go round a text frame, where it stands and by what that is measured, its size, the room round it, its anchor, and taking it off |
| Header, Equation | what goes in, how it is set, and Done |

- **Names stand beside the icons on a page of a few things to do; a page of many (Home, a table, an equation) has icons alone.** Tools a page shares with every other of its kind, and arrows on to the next, are icons beside named ones.
- **One thing is in one place.** Which drawing lies over which is in Bring Forward and Send Backward; in front of the words and behind them is in Wrap Text.
- **Left out, since the file or the page would not have it**: a chart's and a diagram's turn (Word has none either), the simple and the original ways of seeing changes (the engine shows them or leaves out what was deleted), Set as Default (there is no template here to set it in), and another file as an object (its picture is drawn by the app that made it).
- **Left out, though the engine has it**: a program's controls in a page.
- **Left to the app or the system**: a new window, windows put side by side, a screenshot, dictation, translation.
- **The box written in stands level** (`patch::upright`), its words with it, and is turned again when it is left; Word does the same.
- **Borders go on the cells chosen as a block, and on the whole table with none** (`line_cells`): the engine has them for a table alone. An edge between two cells is written on both.

## Beside Word

Pages were compared with Word 16.118's own PDFs of documents made for it: what differs is in the engine, so its rules are in `vendor/wordcraft-layout/UPSTREAM.md`. Still apart by a line here and there: a face whose letters come from another (Chinese in MS Mincho, PingFang), where Word gives the line another height; and a paragraph squeezed to both margins where a mark hangs; and a border of art round a page, which is drawn as a single line.

- **The caret is one point wide at any zoom and as tall as the letter before it.** The line's height is for the selection.
- **The headers and footers are pale while the text is written in**, and the text while a header is (`side::Look`).
- **A tool that says how a paragraph is set reads it resolved** (`doc.styles.resolve_para`): its own properties are empty where a style or the document sets it.
- **Macros are kept and never run.** A `.docm` opens as any document does, with no question, and its project goes back into it as it was; so do a `.xlsm`'s and a `.pptm`'s. There is nothing here that runs one.

## Faces

A document is to break its lines and its pages where Office breaks them on a computer that has no Office. Full agreement is not the aim (settled December 25, 2026): most documents are.

- **No face of Microsoft's is carried, served or measured by us**, a subset of one and its outlines in any other form among them. One that Microsoft offers is fetched from Microsoft, by the person's press, under its terms: Aptos, whose license lets a person install it and lets nobody pass it on (`file_core::aptos`). Office's cloud fonts are for subscribers in Office's own apps and are left alone.
- **A face that is there wins, and the file is never changed by it.** A document keeps the names of its faces when it is saved.
- **The open faces are Open Metric Fonts'**, one pack on the standards' release `office-fonts-v1` (`file_core::look_alikes`). Laid out beside the original where Office had it, in 54 of 56 families every line broke at the same letter and stood as tall; the other two, Rockwell and Symbol, are the Mac's own and are not taken. Aptos Display, Light, SemiBold, Serif and Mono, Calibri Light, and Segoe UI Light and Semibold have no original here and were not compared.
- **A list of faces has every one of this machine** (`font_list.rs`, `Picker::open_faces`), in Word, Excel and PowerPoint: the theme's, those of a workbook's cells, the last chosen, all of them, and over them the machine's own collections. It opens at its top, as Office's does. A family is there once, by its name in letters of its own where the system is set to a language that reads them, and the window's own language after those: Sekai in English on a Mac in Chinese and English has 霞鹜文楷等宽, as Word has. An app that was given a language of its own is told of that one alone by `preferredLanguages`, so `sys::languages` reads the system's (December 29, 2026). Names in letters of the person's come first, by how they sound.
- **The collections are Font Book's, read each time the list opens** (`sys::font_sets`), and lead on as Office's do (`office_ui/cards.rs`): a collection has a card of its families, and a family one of its faces, the family itself over them. One of every face with letters of one width (a query for that trait, and no list of names) has Office's own such faces too, which the system knows nothing of.
- **A family and a face are found by more than their names.** A family is found by each of its names in any language, in either hand of Chinese, by how a Chinese one sounds or by its first letters (`cangerjinkai`, `cejk`; `file_browser::names`, which the products' own lists of fonts use too), and with a weight after it (`仓耳 W04`).
- **What is written is the English family name Word knows a face by** (name ID 1): TsangerJinKai02 W04 for one weight, and for a family chosen as a whole its own name or, where no face has that for its own, its plainest face's (`Family::plain`). Word for the Mac finds neither the bare TsangerJinKai02 nor 仓耳今楷02 W04. Bold and italic are the letters' own.
- **What a face is set in is said in its field's tooltip and at the foot of its list** (`Picker::lacks`), and where something can be fetched for it a press there goes to the product's page of faces (`Host::faces`). A product that names no such page has the tooltip alone.
- **A face installed while the app runs is taken up** (`office_faces::watch`): the system tells of it (`kCTFontManagerRegisteredFontsChangedNotification`, as the app comes to the front), the font folders are read again off the main thread once it has told of nothing for a moment, and the open documents are laid out anew where a face one of them asked for has come. Nothing listens before the first document that asks for a face.
- **A deck's faces are Embedded OpenType files**, as they are, mixed with a byte, or packed with MicroType Express. The last is unpacked by the W3C's note of March 5, 2008 (`mtx.rs`), written from the note and compared with three published faces point by point and instruction by instruction. The tables of widths at one size of dot are left out. What one file may take is 64 faces and 64 MB, unpacked. A face that the machine has, or that came with a document before, is not read out of the file.
- **The Latin letters in Microsoft YaHei and DengXian** are of other widths in what stands in for them, and a line with many of them may break elsewhere.

### A face that is not here

A face named in a file is looked for in this order: on this machine, in Office, in the file itself, among the open faces of its widths. What is left goes by Office's own rule, `wordcraft_fonts::missing`, one for each of the three programs. The rule names a face of Office's (SimSun, Cambria), and where that one is not here either, `word::near` has what stands in for it.

Measured on December 29, 2026, in Word, Excel and PowerPoint for the Mac, on a system in Simplified Chinese: some 760 cases, one thing varied at a time, each file saved as a PDF by the program and the PDF's faces read. Word writes what it took into `w:altName` when it saves, and the two agreed. Windows was not measured.

**Word** goes by the font table (`word/fontTable.xml`), the first of these that answers:

1. `w:altName`, where a face of that name is here. The whole value is one name, a comma included ([MS-OI29500] 2.1.262). A Latin one is passed over where the character set is an East Asian one.
2. `w:charset`, with `w:family`: 86 is SimSun for `roman` and Microsoft YaHei for the rest; 80 is Yu Gothic; 81 is Batang or Malgun Gothic; 88 is PMingLiU or Microsoft JhengHei.
3. How the name begins (`by_beginning`): Arial, Helvetica and Liberation Sans are Arial; Times is Times New Roman; Courier is Courier New; Segoe UI, Myriad Pro and Open Sans are Segoe UI; and some others.
4. `w:family`: `roman` is Cambria, any other is Calibri. For Hebrew and Arabic Times New Roman and Arial, for Vietnamese Arial, for Thai Angsana New and Browallia New.
5. A face the table does not have is Cambria, or SimSun where its name is in East Asian letters.

`w:panose1`, `w:pitch` and `w:sig` change nothing: a face of code is set in Calibri. Bold and italic are the substitute's own. The body, a heading by the theme and a cell of a table are alike. East Asian letters whose face is a Latin one, or is missing and has a Latin one in its place, are in SimSun, and Korean in Batang, whatever the language of the run (`word::lent`). A weight that is not here of a family that is ("TsangerJinKai02 W09") is a missing face like any other: Cambria, and SimSun for its Chinese.

**PowerPoint** goes by `charset` alone: Microsoft YaHei, Yu Gothic, Malgun Gothic, Microsoft JhengHei, whatever the family. Then the beginnings of names, then Calibri. `a:ea` with no character set is Microsoft YaHei, before what the theme names for the script. `panose` is not implemented in Office ([MS-OI29500] 2.1.1397), and the family in `pitchFamily` counts only where its pitch bits are 0 (16, a roman, is Cambria; 18 is Calibri). A weight of an East Asian family is set in the family.

**Excel** takes the family a name begins with, less its last words, where that is here ("Verdana Foo" is Verdana, "Avenir Next Black" is Avenir Next). Then `charset`, where the font says its `family` too: SimSun, MS Mincho, Malgun Gothic, PMingLiU. Then Times New Roman, or SimSun for a name in East Asian letters. In its PDF a missing face that is bold or italic came out in Helvetica, where a cell here is in Times New Roman's own bold.

- **The first file to name a face is believed** for as long as the product runs (`missing::say`), as in Word ([MS-OI29500] 2.1.261): an open document stays as it is when another comes.
- **What a program takes for a face is read in with the file** (`office_faces::bring`), so the pages, the window and the PDF have it.
- **Nothing of it is written.** The names in the file and its font table stay as they were. `a_folder_in_its_faces` (`office_faces.rs`) makes PDFs of a folder's files, to hold beside Office's. Word itself puts what it took into `w:altName` and a number of its own into `w:panose1`.
- **An older .doc says the same of its faces**, and keeps it when it is saved as a .docx (`font_table` in `wordcraft-docbin`). An .rtf and an .odt say the family, and the .rtf the character set.
- **Where the product goes further than Word**: a family by its own name (TsangerJinKai02, whose faces Word for the Mac knows as TsangerJinKai02 W01 and so on), 楷体_GB2312 and 仿宋_GB2312 in a KaiTi and a FangSong where Word has SimSun, and the names this table knew before (`substitutes`, the Persian faces among them).
- **Where it is not Word's**: Word fetches a face of Office's cloud as the file opens, and here it is a missing one; and with an East Asian character set, a Latin other name and no `roman`, Word took a face of its own finding (Baoli SC, BM DoHyeon), and this takes the one by the character set.
- **Chinese in a cell whose face is a Latin one** is in SimSun and Korean in Batang, as in Excel, in the window (`office_faces::behind`) and in the PDF, or in what stands for those two where they are not here.
- **In Japanese, Korean and Traditional Chinese** the product lends its own first face of the region for Chinese letters without one. Word was not asked in those languages.

How tall Word makes a line of an East Asian face, in ems (`word::EAST_ASIAN`):

| Face | Line | From |
|---|---|---|
| SimSun, SimHei, KaiTi, FangSong, MS Gothic | 1.3 | ElyOffice's makers, on Word's pages |
| Microsoft YaHei; DengXian; Microsoft JhengHei, Malgun Gothic | 1.72; 1.36; 1.73 | the same |
| MS Mincho | 1.3 | its box is an em, and Word's line three tenths more ([office-open-xml-viewer](https://github.com/yukiyokotani/office-open-xml-viewer/pull/1832), 72 pages of Word's) |
| Meiryo | 1.95 | the same, and [Reglet 1.7.16](https://github.com/m-rehder/Reglet/releases/tag/v1.7.16) from Word for Windows |
| Yu Gothic, Yu Mincho | 1.43 | the first of the two: 42.96 points at 30 in Word for the Mac |
| Batang, PMingLiU | 1.3 | three tenths more than the em their boxes are, as with SimSun |

Word for Windows gives the two Yu faces 1.67, since it goes by another of a face's heights than Word for the Mac, and those two are the ones whose heights differ. The Mac's is taken, as for a face that is installed.

Lines that break elsewhere with Office's faces hidden, in paragraphs of words, of figures and marks, and of names and accents, and the pages of 72 of them (December 28, 2026, `breaks_elsewhere` in `office_faces.rs`, against the same engine with Office's own faces):

| Face | With the open faces fetched | Without |
|---|---|---|
| Arial, Times New Roman, Calibri, Cambria | none | none |
| Aptos, Candara, Corbel, Constantia, Calibri Light, Consolas, Garamond | none, and as many pages | most lines, up to two pages of 17 |
| SimSun, SimHei, KaiTi, FangSong, DengXian | the same as without | none in Chinese alone; most lines with Latin words or figures in them, up to one page of 14 |
| Yu Gothic, where macOS has its own | the same as without | none |
| Yu Mincho, Meiryo, MS Mincho | the same as without | none in Chinese alone, some with Latin words or figures, as many pages |

Not checked: Aptos Display and Segoe UI, whose originals are not here; and the same documents beside PDFs made by Office itself, since making those takes Office's own export by hand. `FILE_VIEW_MADE=<a folder>` leaves the documents for it. The PDFs hold Microsoft's faces and stay out of the repository. `FILE_VIEW_NO_OFFICE` hides Office's faces from a probe too.
