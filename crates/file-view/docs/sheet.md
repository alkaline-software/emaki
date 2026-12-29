# Tables

A comma- or tab-separated file, a Parquet file and a workbook are all one grid (`src/sheet.rs`), with the same keys, selection and menus. What the grid shows is `sheet/data.rs`: a text file's `Table` (`file-core/src/table.rs`), or a workbook held by GridCraft's engine, where every change is one of the engine's commands run by its id.

## The parts

| File | What is in it |
|---|---|
| `file-core/src/table.rs` | a text file as a table: rows as places in the text, changes, undo |
| `file-core/src/table/query.rs` | sorting, filters, a column's figures, finding, repeated rows |
| `file-core/src/table/ops.rs` | changes to a cell's words, and how a fill goes on |
| `file-core/src/table/export.rs` | cells as CSV, Markdown, HTML, JSON, LaTeX |
| `src/sheet.rs` | the view: selection, scrolling, the pointer, zoom, saving |
| `src/sheet/paint.rs` | the drawing: cells, heads, what is chosen, charts, pictures |
| `src/sheet/edit.rs` | the field, the keys, the clipboard, filling, rows and columns |
| `src/sheet/menus.rs` | the menus, and `menu_act`, which every choice, tool and key comes to |
| `src/sheet/tools.rs` | a workbook's pages of tools (Home, Insert, Page, Formulas, Data, Review, View, and one for the table, the PivotTable, the chart, the picture or the shape chosen), what each tool runs and what it asks |
| `src/sheet/more.rs` | Home's second row, the Page, Review and PivotTable pages, what a row of a menu has under it (`more_of`), and what they ask |
| `src/sheet/objects.rs` | charts, pictures and shapes over the cells: drawing, choosing, moving, sizing, writing in a shape |
| `src/sheet/form.rs` | a card of options: lines of fields, choices, switches, things of a list and small buttons |
| `src/sheet/dialogs.rs` | what each card holds and does (`Topic`, `plan`, `answer_form`): sorting, protection, repeated rows, text to columns, validation, subtotals, pasting, the page, names, links, views |
| `src/sheet/pivots.rs` `works.rs` `arrange.rs` | the cards of slicers and PivotTables; of what-if, the watch window, steps, errors, Solver, Data Analysis, rules and combined charts; and the turning, cropping, coloring, ordering, lining up and grouping of objects with the Selection Pane |
| `src/sheet/slicers.rs` `gutter.rs` `pages.rs` | slicers and timelines, drawn and pressed; the outline beside the heads; Page Break Preview and the arrows of a trace |
| `src/sheet/panes.rs` `leaves.rs` | the parts the grid is drawn in (panes held still, a window parted in panes, the leaves of a page), each a zone of lines with how far they are moved; Page Layout with its leaves, its rulers and the headers written where they stand |
| `src/sheet/controls.rs` `forms.rs` | form controls: made up of pieces the window and the paper both draw, and what a press on one does; drawn on the sheet, set, and tied to other objects in a group |
| `src/sheet/inks.rs` `things.rs` | ink over the cells (`ink.md`); icons, equations, diagrams, 3D models, a background taken out, the thesaurus and the accessibility check (`parts.md`) |
| `src/sheet/art.rs` `steps.rs` | a picture made as its look says and a shape's outlines; a formula's steps and what is doubtful |
| `src/sheet/keeps.rs` | the test of what a workbook has that is not shown |
| `src/sheet/letters.rs` | words drawn at a turn |
| `src/sheet/slant.rs` | a cell that leans with its words: its corners, fill, lines, and where the words stand |
| `src/sheet/runs.rs` `paint/writing.rs` | the looks of letters inside a cell while it is written in: which stretch has which font, what a tool changes of the chosen ones, and the words painted with their looks, the caret and the choice among them |
| `src/sheet/turns.rs` | a chart in three dimensions turned by its handle or by figures, and what its columns are |
| `src/sheet/refer.rs` | a cell's address in a card, given by pressing or dragging on the sheet: which fields take one (`of_form`, `of_asked`) and how it is written in them |
| `src/sheet/books.rs` | Workbook Links: the books a workbook leans on, their values read again, another put in one's place, a link broken |
| `src/sheet/names.rs` | the cells a formula names, for the frames round them and the `$` |
| `src/sheet/ghost.rs` | what comes next in the cell being written in (`editor.md`, What comes next): what is sent of the sheet, and its keys |
| `src/sheet/filter.rs` `find.rs` `side.rs` `strip.rs` | the filter's card, the find, the list at the side and a comment's card, a text file's tools, the zoom, the bar and the foot |
| `src/pane/grid.rs` | the grid in a pane: its text to and from the code editor, saving, a workbook's password |

## Keys

| Keys | |
|---|---|
| arrows, ⇧ and arrows, ⌘ and arrows | move, take the block further, go to the end of what is filled |
| ↩, ⇧↩ | the cell under, the cell over; after ⇥, the column that began in |
| F2, a double click, a letter | write in the cell; a letter writes over it |
| ↩, ⇥, ⇧ with either, ⌥↩, ⌘↩, esc | done and down, done and across, the other way, a new line, done and stay, as it was; with several cells chosen ↩ and ⇥ go round those, which stay chosen |
| in a formula: arrows, ⇧ and ⌘ with them, F2, F4 or ⌘T | point at a cell, take the block further, to the end of what is filled; the arrows given to the words and back; the `$` of the cell at the caret. A press on another sheet's tab, or ⌃ and a page key, shows it to point at a cell there |
| the frame of what is chosen, dragged | the cells moved, formulas following; with ⌥ another of them |
| ⌥ and an arrow, ⌥⇧ and an arrow | a row or a column put in on that side; the chosen ones moved |
| ⌘⌫ | the chosen rows or columns taken out |
| ⇧space, ⌃space, ⌘A | whole rows, whole columns, the filled cells around and then all (a text file: all) |
| ⌘home, home | the first cell that scrolls with the sheet at its beginning, the first of the row |
| ⌘D, ⌘R, ⇧⌘D | fill down, fill right, the rows once more |
| ⌥⌘C, ⇧⌘V | copy with the columns' names, paste values |
| ⌘F, ⌘G, ⌘E, ⌃G | find, the next, what the cell says, go to a place |
| ⌘B ⌘I ⌘U ⇧⌘X, ⌥=, ⌃` | in a workbook: marks (in a cell being written in, on the letters chosen), a sum, formulas shown |
| ⌘K, ⌃T, ⌃⇧L | a link, a table, the filter |
| ⇧⌘K, ⇧⌘J | rows or columns grouped, ungrouped |
| ⌃F3, ⌃⇧F3 | the names, names from the chosen cells |
| F9, ⇧F9 | calculate all, the sheet |

## The pages of tools

Each page holds what Excel for Mac's tab of the same name holds, as far as the engine can do it and the file can keep it. What Excel has in a dialog or in a menu is in a menu here.

- **Home** is icons alone, as Excel has it. Its first row is what a sheet is opened for: the font, the looks, the three alignments with wrapping and merging, the sum and the sort, the number formats. Its second is the clipboard, the letters' size and effects, the vertical alignments, indents and direction, the styles, the cells, and what fills, clears, replaces and selects.
- **Every other page** has names, since each tool there is a thing of its own to do. View, Review, a picture and a shape are one row and the rest two, whatever the width (`Ribbon::breaks`), and in less room the names go before any tool does.
- **A tool with kinds has them behind the arrow after it** (`Tool::kinds`), and the press alone does the usual one: the underline, the wrapping, the merge, the sum, the paste, the filter, a table's total row, a report's refresh, Calculate Now.
- **What Excel asks in a dialog is a card under the tool** (`card:` and its topic). It is as wide as its words need in the language, holds as many whole lines as there is room for under it, scrolls past that by whole lines with a line at the edge, and keeps ⇥ to itself. A thing in a list is words that are pressed; it is a field only while its name is written (`WRITING`).
- **A row of a menu that ends in `…` and begins with `more:`** opens its own list, or a card of drawings, in the menu's place: the rules of conditional formatting, a chart's legend and trendline, the outline's levels, the kinds of chart used less.
- **The find stands at the right of the pages' names**, as in Word. A table that is a text has it at the end of its row.
- **Nothing is on two pages that Excel has on one.** The header and footer are on Insert, the comments' older notes on Review, the zoom's own sizes in the zoom's menu.
- **A table that is a text** has one row of icons, all in sight at 1280 points: sorting and filtering first, then rows and columns, figures, words and the find.

## Rules

- **What nobody touched is saved byte for byte.** A row is a place in the text as it was read. Only a changed row is written anew, and in it only the changed cells; quotes, spaces, line ends and a missing last line end stay. Never save a text file by writing its cells out.
- **One thing done is one step of undo.** Work that takes several changes goes through `Table::together`, or `BookData::gather` for a workbook.
- **The field has the keyboard all the time**, unseen over the chosen cell until something is in it. That is how an input method's first stroke opens a cell. The grid hears keys first (`cx.intercept_keystrokes`) and takes its own; a key it does not answer must be left alone, or it never reaches the field.
- **What is still being written counts.** An open cell and a shape being written in make the file changed, go into the drafts, and go in before a save, a Save As or a turn to the text (`SheetPane::finish`). Ask `SheetPane::dirty`, never `Data::dirty`, for whether a file has changes.
- **A window that is no longer in front leaves the cell open.** The field loses the keyboard then too, and a commit there made the next letter write over the whole cell.
- **What the workbook refuses stays open as it was typed** (`SheetPane::enter`), and whoever asked for the commit stops there: `commit` and `finish` answer false.
- **What stands beside a table goes back with it.** The names' rows, the widths and the filters are not in `Table`; a change that moves columns or takes the names out goes through `TextData::shift`, or an undo leaves them on the wrong ones.
- **A workbook's steps are gathered from a `Mark`** taken before them, never by counting the undo list: the engine keeps a hundred steps, and the count stands still from then on.
- **An object is taken where its own part of the grid shows it** (`object_in`): with rows or columns that stay in view, one object is drawn once in each part.
- **Where a line stands is asked of the zones** (`sheet/panes.rs`), never worked out from the grid's place alone: `off_of` for a line, `place_under` for a point, `span` for the pane in hand. The grid's own place (`at`) is that of the pane in hand, and a press or a wheel takes the pane under it in hand (`take_pane`). A line that shows in two panes has its field and its cards in that one.
- **How a window is parted is no change of the workbook** (`panes_keep`): it is said there as a sheet is left and as the file is saved. Parted or made whole by a tool it is a step to undo.
- **Page Layout is parted by the widths the window has** (`ruled`), as the print is, and Page Break Preview with it: by the file's own the leaves ended where the print does not.
- **A form control is worked by a press and chosen by a right one, or with ⌘**, as in Excel. Chosen it is an object like the others: `What::Control`, with its hands, its place in the order, a name in the Selection Pane. A kind chosen in the tool is in the hand until it is drawn (`Controls::making`), and a press alone makes one as wide as its words. A group box or a label gives way to what lies under it, but to a right press.
- **A group with a form control in it is a `Tie`** (`gridcraft-model`): its things stay in the sheet each by itself, since a control in a group is still pressed, and `What::Tie` is chosen, moved, sized, ordered, hidden and copied as one. A group of pictures and shapes alone is one shape, as before. In the file both are Excel's `grpSp`.
- **The order controls lie in is the drawing's.** The old drawing (VML) has numbers for it too, which Excel leaves as they were and does not read.
- **A cell a control is linked to anew has what the control says**, and stays empty where that is nothing: not ticked, no row, 0. A bound that leaves the value out takes the value and the cell along. The options of one choice have one cell, which the first of them has in the file.
- **Evaluate Formula goes in Excel's order** (`Steps`, `steps.rs` in `gridcraft-engine`): from left to right, what a function is given before the function, a cell as its value where a value is wanted and as itself where the function takes cells, `IF` and `CHOOSE` down the side they take, the other shown as #N/A. A part is always worked out from the formula as it was written, never from the words it is shown as: an empty cell is shown as 0 and stays empty. Excel for Mac has no such command, so the order is Microsoft's own page about it for Windows, and each step's value was set beside what Excel for Mac says of the same expression.
- **What a control says is in its cell** (`control_says` in `gridcraft-model`): the control's own value is only for one with no cell, and is written from the cell at a save. A press held or a bar dragged is one step to undo.
- **A diagram goes into the file without the studio's definitions** (`thin` in `sheet/things.rs`): Excel lays every diagram out by the definition in the file and never by the drawing beside it, and with none there it has its own by the name in the data, and writes it in as it saves. With the studio's short ones every layout came out in Excel as a row of boxes (December 2026).
- **A pair of kinds of chart is told by its axes**: the first axis in the file is the first pair's, whichever kind stands before the other. Excel writes the columns first, though they are on the second.
- **What a workbook has that is not shown is written back** (`kept.rs` in `vendor/gridcraft-xlsx`): groups, diagrams, linked pictures, a sheet that is a chart, the newer looks of rules and small charts, words of several looks in a cell. What cannot be is a warning that begins with `not kept: `, and then the workbook is saved under another name and says so as it opens (`told`). A warning of the reader is never dropped unread. An object that is not shown is a shape of a kind nothing is read as (`is_stranger`): it has a place, so it goes with its rows and columns, and is neither drawn nor chosen.
- **Words of several looks are known by the words a cell shares, never by what they say** (`rich` in `kept.rs`): two cells that say the same keep each its own. A command that gives a font gives it to every run (`font_of` in `sheet/data.rs`, `restyle`); a new one is added there. Replaced by a find or another command, a cell's words keep their looks where they are the same, and what is new has the look of what stands before it (`reworded`, `reruns`). A line of several sizes is as tall as its largest, in the window, on paper and in a row's height alike (`broken_in` in `sheet/fit.rs`).
- **Letters are given a look while their cell is written in** (`Letters` in `sheet/runs.rs`), as in Excel: a font's tool or key changes the letters chosen alone, and with none chosen what is typed next. Which commands those are is `of_font`; `gridcraft_engine::cmd::format::dressed` says what each does to a font, and `SheetPane::run` asks the letters first. A formula and a figure have one look, so there the tool finds the cell written and changes the whole of it. The looks go in with the words as one step (`BookData::lettered`), and into a draft (`Typed`). Words all of one look have it as the cell's own font. ⌘Z takes back a look before it takes back what was typed before that look.
- **A cell with looks of its own is painted while it is written in** (`paint/writing.rs`), by what paints it when it is read (`Setting`, `Laid`), so nothing moves as it opens: letters of several looks, small ones over or under the line, a line under or through them, a link. Only a cell of one plain look is drawn by the field, which has one size of letters. A new look of a cell that the field does not draw is a condition in `painted`. The bar shows the words' color, weight and slope (`field_looks` in `sheet/proof.rs`). No gray words are suggested among painted ones.
- **A chart is worked out when something of it is another** (`Charted` in `sheet/objects.rs`): its cells, its size, its face or how it is seen. Its lines and areas are kept ready to be painted, there or moved, while it is in view, and no more than six thousand of them (`KEPT`): a surface of sixty rows by sixty has eighty thousand, and held it weighed a gigabyte. What a chart is drawn by that is not in `ChartOf` leaves an old drawing on the sheet.
- **The looks of words are read as their cell is looked at** (`Rich` in `sheet/data.rs`) and kept while the file's own strings are the same. A sheet of twelve thousand such cells had them all read again after each change.
- **A chart in three dimensions is turned by its handle** (`turns.rs`): the pointer's way is the eye's (`Chart::see`, which holds what a pie and right angles can be seen by), nothing is changed in the workbook till the button is let go, and that is one step. In Excel's words X is how far it is turned round and Y how far it is tilted; the file's `rotX` is the tilt, and its `perspective` twice the angle Excel shows.
- **A copied sheet is given what the first keeps** (`copy_to`), since the engine copies none of it. What belongs to one sheet alone (embedded objects, a query's table) stays, and the save says so. Form controls are the model's and go along: they are written anew.
- **The theme is the file's own to the byte while nobody changed it** (`whole.rs`), since it names a face for each script, and Excel in Chinese or Japanese sets its cells in those. A face or a color changed goes into it and leaves the rest.
- **A changed object is patched** (`patch.rs`): what is changed goes into its own XML. New looks of an object are added there and in the reading both, or the next save loses them.
- **A report's style is drawn and never written in its cells** (`dress` in the engine), or Excel would have it twice.
- **What went is said as `SheetEvent::Done`** (`tell`), and what did not as `Said` (`say`), which the window shows as a warning.
- **A figure is not always a number.** Twenty of them are more than a float holds: a fill counts in whole figures, a sort that finds two alike compares their words, and a table saved as a workbook writes a column of codes as words (`as_book`).
- **Only the cells in view are looked up.** Nothing in `paint` may go over all rows. What has to (a sort, a filter, figures, a find) works on a copy off the main thread (`off`), which costs a list of places, and its answer is dropped if the table has changed since.
- **The grid keeps its own place**, as a double. A scroller's offset is a float, which is off by two points 26 million down.
- **A filter's rows are numbered twice.** `TextData::row` gives the table's row under a row of the grid; everything that asks the table goes through it.
- **A workbook's changes are in the drafts as a file of its own** (`SheetPane::draft`; `docs/files.md`). One that opened with a password has none.
- **The work of every tool is in the file.** Each tool of a workbook has a line in `the_work_of_every_tool_is_in_the_file` (`sheet/tools.rs`), which runs it, saves, reads the file back and fails if nothing of it is there. What the comparison there does not look at (views, the picture behind a sheet, connections) has its test in the engine.
- **Choices typed for a cell are written in quotes** (`Asked::Offers`): the engine takes them bare and writes them bare, and a list with no quotes is a broken formula to Excel. Choices kept in cells go in as the cells.
- **A chosen object takes the keys and the clipboard** (`object_key`, `object_act`), and no cell is framed while it is chosen.
- **On a dark page a table's pale bands are the window's ground tinted**; a ground a person gave a cell is drawn as it is.
- **The engine's own choices are checked where they could lose something**: its AutoSum writes in the row under a block whatever that holds, so `sum` finds an empty one first.
- **A Parquet file is read, written in and saved as a CSV is** (`parquet_file.rs`, Apache's own `parquet` and `arrow` crates), and goes back as Parquet: each column in the type it had, with the codec, the size of the row groups and what another program wrote about the file. A missing value is an empty cell, and an empty text is `""` in the cell, so the two stay apart. A column a cell no longer fits (a word among whole numbers) is written in a type that holds it, and the notice names the column; nothing typed is refused.
- **A Parquet file that was not read whole is never written over** (`Shape::whole`): more than five million rows, bytes too many to spell out, or a type with no way back from words. It opens to look at, and a save asks for another name.
- **Figures with a comma for their point** are read so where a file parts its cells by semicolons and its first rows have such figures (`Cells::comma`): how a column stands, its order, its filters and its sums. Ask `query::figure` and `query::value` with it.
- `.xls`, `.xlsb` and `.ods` are read, and saved as `.xlsx`. The formulas and names of an `.ods` are read as Excel writes them (`openformula.rs` in `vendor/gridcraft-xlsx`). One that asks for a function there is not here, for another file, or for what Excel has no word for keeps what it came to, and the window says so as it opens.
- A text written in letters its file's encoding lacks is saved in UTF-8, and that is said. A workbook opened with a password is saved without it, and says so as it opens.
- A file whose lines end in a carriage return alone, as an old Mac wrote them, is cut by it and keeps it (`table::index`).
- Text is cut with the separator its first lines agree on (`table::sniff`). The foot names it, and a press there reads the file with another, which changes nothing in it.

- **What a filter keeps out is not touched.** The engine's commands write in every row of a block, those out of sight too. `BookData::run` puts those cells back after a command on cells (`on_cells`, `spare`), `SheetPane::lines` leaves their rows out of what is deleted or doubled, and a copy takes the rows in sight. A new command on cells is one of `on_cells`, and new work that goes over a block by itself asks `kept_out`.
- **A change begins with `SheetPane::mind`**, which keeps what is chosen for the undo to come back to: `run` and `put` call it, and whatever changes the workbook or the table another way calls it first. Without it an undo chooses A1 and takes the view there.
- **The view goes by `sight.rs`** (`docs/design.md` in the standards): `look_at` for a place jumped to (the find, the name box, a comment, an error), `reveal` for the cell the keys move, and nothing for ⌘A, for a look given to what is chosen, or for an undo while any of what it chooses is in sight.
- **The cell being written in is on a sheet of its own** (`Edit::on`): another may show while its formula is given cells there. Whatever ends the writing comes home first (`come_home`), and what asks for the cell's words asks `Data::holds_on`, never the sheet that shows.
- **Rows cut from among others a filter hides are moved run by run** (`move_runs`): cut as one block they take the hidden ones along.
- **What the engine says is said in the window's words** (`SAID` in `sheet/data.rs`): a new command's refusals get a line there.
- **Many values go in at once** (`BookData::put_plain`): one command for each cell took more than half a minute for a Replace All over a large sheet.
- **What an input method is composing opens the cell** (`SheetPane::composed`). It is said by no change of the field, which is only drawn anew, and taken back it leaves the cell as it was.
- **A drag is followed off the grid** by a listener of the window's own (`drawing` in `sheet/paint.rs`): an element hears the pointer only while it is over it, and a choice dragged to the foot stopped there.
- **What is written stands where it was read** (`Hand::stand` in `sheet/paint.rs`): a cell opened with what it shows keeps its side, its line and its breaks, and grows from the side its words are at. A formula begins at the left, and so does what is typed over a cell that names no side. Several lines written by hand in the middle or at the right are at the left while they are written: the toolkit's field has one side for all of them.
- **Merged cells are the first of them for a press**, whichever part of them it is on: the others hold nothing, and one was opened and written in under the words of the first.
- **A shape's words, a control's, a header's and a chart's titles are painted by what paints them when they are read**, while they are written too (`naming::Written`, `docs/viewer.md`). A header's codes of face and size are kept beside what is written (`looks` in `leaves.rs`).
- **A name in a card's list is written over in its line** (`Line::written` in `sheet/form.rs`): in the Selection Pane, the Name Manager, the scenarios and the custom views, by a second press on it. The card stays, and whatever else is pressed in it takes the name along.

## As Excel has it

Measured on Excel 16.118 for the Mac. `sheet/fit.rs` has the sizes and `sheet/table.rs` the styles of tables; `vendor/gridcraft-*/UPSTREAM.md` has what is in the engine.

- **At 100% a point is a pixel.** A column is `round(dots * 6 / 7)` points wide for the file's dots; one with no width is 53. A cell keeps 5 points clear, half on each side, and its letters are set at whole points.
- **A row of one line** is as tall as the face's line less one, at least 15, and one of several lines is that many times as tall. Excel fits every row that has no height of its own as it opens a file, and none when a column's width changes, so the grid does the same. On Windows the face's height is the one it gives Windows (`usWinAscent`): the Calibri there and Office's on a Mac differ in the other.
- **A number too long for its column loses decimals first** (`floor((w - 5 - minus) / 6)` characters), and is a row of `#` only when what is left does not fit.
- **A number never wraps**: in a cell that wraps it is rounded or a row of `#` as in any other.
- **Turned words stand by how they are turned**: 90 and below 0 at the right, 1 to 89 and -90 at the left, stacked in the middle.
- **A date in the short or long form of the machine follows its region**, as Excel shows it, whatever the file was made with.
- **A chart, a picture or a shape nobody touched is saved as it was read**, moved or not. The model knows a part of what one can say.
- **Borders** (`sheet/borders.rs`): two cells share one line, the heavier of what they ask for, on the grid's own line. A double line closes round each cell. Dashes are counted from the sheet's corner, so they go on from cell to cell. Words that run over the cells beside them hide the lines they cross, the grid's too. A cell whose words are turned and that has any line about it, its neighbors' too, leans as they do (`sheet/slant.rs`): it stands on its foot, its head is as far along as the slant takes it, and its fill, its lines and its words go with it; the side it shares with one after it that leans is that one's. Upright words and those a quarter turned lean nothing.
- **A column no one gave a width widens for a figure typed in it** (`BookData::widen`), as part of the same step. Words never widen one.
- **A cell's rule is asked as it is typed in** (`BookData::refused`): one that stops keeps the cell open, one that warns says so and lets it in.
- **A cell's face that is not here** is set as Excel sets it (`docs/word.md`, A face that is not here), and `office_faces::in_cells` is the one answer for what is painted, measured (`sheet/fit.rs`) and printed. The window takes the first face of a file alone, so another of the same file is given to it as a file of its own (`alone`): PMingLiU is the second of MingLiU's.
- **A cell is written in where it stands** (`Hand` in `sheet/paint.rs`): the field has the cell's face, size, ink and ground, and its words do not move as it opens.
- **`TODAY()` and `NOW()` go by the clock of the place the machine is in** (`vendor/gridcraft-core`), and so do a rule for this week, a filter for today and the year of a date typed without one.
- **A table has no spelling marks until they are asked for** at its foot (`Kept::tables_checked`; the owner's decision, December 29, 2026). It goes for every file that is a table, a workbook as much as a CSV, and is apart from the check of texts. Their language is told from all the words in view together, since a cell holds one or two, or is the one chosen at that file's foot. A table inside a document is part of its words and is checked with them. F7 and Spelling on the Review page read a table whichever way that is.
- **Words in cells, where they are checked, are read as they come into view** (`sheet/proof.rs`): text only, never a formula, a number or a cell in a monospaced face. The marks are drawn where the letters are.
- **A format is tidied before it is saved.** Excel calls a file damaged for one wrong letter in it.

Of 230 formulas run in both, these differ: the names of dates by region, the sign `DOLLAR` puts, `VALUE` of a date written another region's way, and the last figures of `MINVERSE` and `BESSELJ`. A data bar reaches the whole cell, where Excel's stops at nine tenths.

## Looking at it

`FILE_VIEW_MADE=<folder> cargo test -p file-view` leaves the file each tool's test made, for Word, Excel and PowerPoint, to open in Office itself. `FILE_VIEW_BOOK=<path> cargo test -p file-view a_book_to_look_at` writes a workbook with a table, rules, sparklines, checkboxes, turned words, a comment, a list, a link, a chart and shapes.

## Cards and other books

- **While a field of a card waits for a cell the grid is not behind the card** (`refer_room`, `widgets::press_round`): a press there goes to the field, the wheel scrolls the sheet, and the sheets' names are pressed where another sheet's cells will do. The card does what it does from the sheet it was opened on (`refer_home`), so anything new that answers a card goes through `form_act` or `asking`'s `back`. A new field that takes cells is a line in `of_form` or `of_asked`.
- **The engine reads no formula that names another book.** It keeps the text and the value the file had. What such a cell comes to is worked out in `books.rs` alone, by putting the other book's cells in the place of their names in a workbook that is let go of after, and only when the person asks for it. The bar shows the book's name where the file has its number.

## What it does not do

- **Formulas on other books** cannot be written or changed here, and one that names a cell of this workbook as well is not worked out again when that cell changes.
- **New Window** is left to the window: a file is open once.
- **Charts**: maps are kept, and not made. A chart in three dimensions is turned, tilted, made deep and made smaller far off as its file says or a hand turns it (`ChartEye`, `stand.rs` in `vendor/gridcraft-chart`), and a pie has no perspective. A chart whose kind or figures change is written anew, without what the model does not hold.
- **Page Layout** shows the leaves as they are printed, a sheet fitted to so many pages among them, where Excel for Mac shows that one at its full size. A picture in a header is kept and not shown.
- **Data** comes from files of text, which are read again, and from workbooks, which are not. Power Query, the web, databases, the data model and its relationships need Microsoft's service or its engine; a file that has them keeps them.
- **A button runs no macro.** The name of one a form control has is kept in the file. Embedded objects and ActiveX controls are kept and not shown.
- **Letters with an outline or a shadow** (WordArt of Excel's own) are kept and drawn plain.
- **Solver's evolutionary method.** Its other two are here.
- **A custom view** keeps how each sheet stands (its size, lines, heads, frozen panes, chosen cell, hidden rows and columns). It does not keep how the sheet is printed.
