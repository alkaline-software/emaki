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
| `src/sheet/keeps.rs` | the test of what a workbook has that is not shown |
| `src/sheet/letters.rs` | words drawn at a turn |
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
| ⌘B ⌘I ⌘U, ⌥=, ⌃` | in a workbook: marks, a sum, formulas shown |

## The pages of tools

Each page holds what Excel for Mac's tab of the same name holds, as far as the engine can do it and the file can keep it. What Excel has in a dialog or in a menu is in a menu here.

- **Home** is icons alone, as Excel has it. Its first row is what a sheet is opened for: the font, the looks, the three alignments with wrapping and merging, the sum and the sort, the number formats. Its second is the clipboard, the letters' size and effects, the vertical alignments, indents and direction, the styles, the cells, and what fills, clears, replaces and selects.
- **Every other page** has names, since each tool there is a thing of its own to do. View, Review, a picture and a shape are one row and the rest two, whatever the width (`Ribbon::breaks`), and in less room the names go before any tool does.
- **A tool with kinds has them behind the arrow after it** (`Tool::kinds`), and the press alone does the usual one: the underline, the wrapping, the merge, the sum, the paste, the filter, a table's total row, a report's refresh, Calculate Now.
- **A row of a menu that ends in `…` and begins with `more:`** opens its own list, or a card of drawings, in the menu's place: the rules of conditional formatting, a chart's legend and trendline, the outline's levels, the kinds of chart used less.
- **The find stands beside the zoom**, as in Word. A table that is a text has it at the end of its row.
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
- **What a workbook has that is not shown is written back** (`kept.rs` in `vendor/gridcraft-xlsx`): groups, diagrams, linked pictures, a sheet that is a chart, the newer looks of rules and small charts, words of several looks in a cell. What cannot be is a warning that begins with `not kept: `, and then the workbook is saved under another name and says so as it opens (`told`). A warning of the reader is never dropped unread. An object that is not shown is a shape of a kind nothing is read as (`is_stranger`): it has a place, so it goes with its rows and columns, and is neither drawn nor chosen.
- **Words of several looks are known by the words a cell shares, never by what they say** (`rich` in `kept.rs`): two cells that say the same keep each its own. A command that gives a font gives it to every run (`font_of` in `sheet/data.rs`, `restyle`); a new one is added there.
- **A copied sheet is given what the first keeps** (`copy_to`), since the engine copies none of it. What belongs to one sheet alone (controls, embedded objects, a query's table) stays, and the save says so.
- **What went is said as `SheetEvent::Done`** (`tell`), and what did not as `Said` (`say`), which the window shows as a warning.
- **A figure is not always a number.** Twenty of them are more than a float holds: a fill counts in whole figures, a sort that finds two alike compares their words, and a table saved as a workbook writes a column of codes as words (`as_book`).
- **Only the cells in view are looked up.** Nothing in `paint` may go over all rows. What has to (a sort, a filter, figures, a find) works on a copy off the main thread (`off`), which costs a list of places, and its answer is dropped if the table has changed since.
- **The grid keeps its own place**, as a double. A scroller's offset is a float, which is off by two points 26 million down.
- **A filter's rows are numbered twice.** `TextData::row` gives the table's row under a row of the grid; everything that asks the table goes through it.
- **A workbook's changes are in the drafts as a file of its own** (`SheetPane::draft`; `docs/files.md`). One that opened with a password has none.
- **The work of every tool is in the file.** Each tool of a workbook has a line in `the_work_of_every_tool_is_in_the_file` (`sheet/tools.rs`), which runs it, saves, reads the file back and fails if nothing of it is there. A chart of columns and a line together came back as columns, so it is not among the charts.
- **Choices typed for a cell are written in quotes** (`Asked::Offers`): the engine takes them bare and writes them bare, and a list with no quotes is a broken formula to Excel. Choices kept in cells go in as the cells.
- **A chosen object takes the keys and the clipboard** (`object_key`, `object_act`), and no cell is framed while it is chosen.
- **On a dark page a table's pale bands are the window's ground tinted**; a ground a person gave a cell is drawn as it is.
- **The engine's own choices are checked where they could lose something**: its AutoSum writes in the row under a block whatever that holds, so `sum` finds an empty one first.
- **A Parquet file is read, written in and saved as a CSV is** (`parquet_file.rs`, Apache's own `parquet` and `arrow` crates), and goes back as Parquet: each column in the type it had, with the codec, the size of the row groups and what another program wrote about the file. A missing value is an empty cell, and an empty text is `""` in the cell, so the two stay apart. A column a cell no longer fits (a word among whole numbers) is written in a type that holds it, and the notice names the column; nothing typed is refused.
- **A Parquet file that was not read whole is never written over** (`Shape::whole`): more than five million rows, bytes too many to spell out, or a type with no way back from words. It opens to look at, and a save asks for another name.
- **Figures with a comma for their point** are read so where a file parts its cells by semicolons and its first rows have such figures (`Cells::comma`): how a column stands, its order, its filters and its sums. Ask `query::figure` and `query::value` with it.
- `.xls`, `.xlsb` and `.ods` are read, and saved as `.xlsx`. The formulas of an `.ods` are read as what they came to, and the window says so as it opens.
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

## As Excel has it

Measured on Excel 16.118 for the Mac. `sheet/fit.rs` has the sizes and `sheet/table.rs` the styles of tables; `vendor/gridcraft-*/UPSTREAM.md` has what is in the engine.

- **At 100% a point is a pixel.** A column is `round(dots * 6 / 7)` points wide for the file's dots; one with no width is 53. A cell keeps 5 points clear, half on each side, and its letters are set at whole points.
- **A row of one line** is as tall as the face's line less one, at least 15, and one of several lines is that many times as tall. Excel fits every row that has no height of its own as it opens a file, and none when a column's width changes, so the grid does the same. On Windows the face's height is the one it gives Windows (`usWinAscent`): the Calibri there and Office's on a Mac differ in the other.
- **A number too long for its column loses decimals first** (`floor((w - 5 - minus) / 6)` characters), and is a row of `#` only when what is left does not fit.
- **A number never wraps**: in a cell that wraps it is rounded or a row of `#` as in any other.
- **Turned words stand by how they are turned**: 90 and below 0 at the right, 1 to 89 and -90 at the left, stacked in the middle.
- **A date in the short or long form of the machine follows its region**, as Excel shows it, whatever the file was made with.
- **A chart, a picture or a shape nobody touched is saved as it was read**, moved or not. The model knows a part of what one can say.
- **Borders** (`sheet/borders.rs`): two cells share one line, the heavier of what they ask for, on the grid's own line. A double line closes round each cell. Dashes are counted from the sheet's corner, so they go on from cell to cell. Words that run over the cells beside them hide the lines they cross, the grid's too.
- **A column no one gave a width widens for a figure typed in it** (`BookData::widen`), as part of the same step. Words never widen one.
- **A cell's rule is asked as it is typed in** (`BookData::refused`): one that stops keeps the cell open, one that warns says so and lets it in.
- **A cell is written in where it stands** (`Hand` in `sheet/paint.rs`): the field has the cell's face, size, ink and ground, and its words do not move as it opens.
- **Words in cells are checked as they come into view** (`sheet/proof.rs`): text only, never a formula, a number or a cell in a monospaced face. The marks are drawn where the letters are.
- **A format is tidied before it is saved.** Excel calls a file damaged for one wrong letter in it.

Of 230 formulas run in both, these differ: the names of dates by region, the sign `DOLLAR` puts, `VALUE` of a date written another region's way, and the last figures of `MINVERSE` and `BESSELJ`. A data bar reaches the whole cell, where Excel's stops at nine tenths.

## Looking at it

`FILE_VIEW_MADE=<folder> cargo test -p file-view` leaves the file each tool's test made, for Word, Excel and PowerPoint, to open in Office itself. `FILE_VIEW_BOOK=<path> cargo test -p file-view a_book_to_look_at` writes a workbook with a table, rules, sparklines, checkboxes, turned words, a comment, a list, a link, a chart and shapes.

## What it does not do

Rows and columns grouped are folded from the Data page, with no gutter beside their numbers. Slicers and timelines are neither drawn nor written, so a workbook with one is saved under another name. The Page page writes how Excel is to print the sheet (paper, margins, breaks, repeated rows); nothing here prints. Scenarios and the watch window are left out: the engine keeps them where Excel does not look. So are Excel's sheet background, its page views and ruler, custom views, WordArt, SmartArt, icons, equations, the picture's corrections and crop, and the turning and grouping of objects: the model has no room for them, or the file does not get them. A data bar in one flat color is saved as one that fades, so only those that fade are offered. Sorting by several columns at once, grouping a report's dates and folding its fields are in the engine with no card here yet. A combined chart is not made new, since it is saved as a plain one.
