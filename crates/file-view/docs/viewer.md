# Showing files in a product

`file-view` shows a file and lets it be written in; `file-core`, under it, is what a file is with no window. A product has both by path, says who it is, and draws one view. `examples/one_file.rs` is the least of it, a window with one file, and runs: `cargo run --locked -p file-view --example one_file -- <file> [all]`.

## What a product writes

| When | What |
|---|---|
| first in `main` | `file_core::install(Product { name, version, root })`: the name said in a sentence, and the data folder what is fetched, taught and drafted is kept in. `cursors::install()` where the product has the studio's cursors |
| as the app begins | `gpui_component::init`, the product's fonts, then `fonts::set(words, behind)`: the face a document is set in and the faces behind it; the code's is the theme's. `i18n::set(language)`. `file_browser::install`, which is asked for a picture or a file for a document. `shortcuts::install(Window { groups, taken, context })`, where keys can be changed. `file_view::install(host)` |
| then, and at every change of a setting | `pane::set(Settings { … })`: the sizes, the way a file opens, the language of the spelling, what a save formats. Every pane has it at once |
| in the key bindings | `shortcuts::bindings()`, `file_view::key_bindings()`, and `Save`, `FindHere` and `ReplaceHere` on the product's own keys |
| in the asset source | `file_view::load(path)` after the product's folder and before `icons::load` |
| a window | one `Scrollers`, one `Viewer`, and a `Pane::open` for each file; `Viewer::show(pane)` as one comes forward |
| in its render, in order | `widgets::drawing`, `Scrollers::begin`; `Viewer::draw(w, h, covered)` where the file goes; `Viewer::serve` round the root, which hears the commands; `scroll::router` and the elements of `Viewer::over` as children of the root, the last of them after everything the file is drawn in |
| at the two ends | `drafts::load()` before the first window, each draft handed to its file's `Pane::open`; `drafts::settle()` as a window or the app is about to end |

What a pane or the viewer cannot do itself is an event: `PaneEvent` (a notice, another file, a place to save, the file gone or moved) and `ViewerEvent` (a notice, the words' size, which is a setting).

`Host` says the rest: where the little that is remembered is kept (`Kept`), with what a file is opened elsewhere, which tools there are, and how all of it is fitted to the product's window: where the pages and headings are listed (`navigation`), where a file is saved, looked through and turned (`acts`), and how tall the rows are (`rows`). Each has the plain answer already, a window that is the file's.

## Which tools

A product shows every tool (`Tools::All`) or those it lists by id (`Tools::Only`); `BASIC` is a short list to begin from. A page of Word, Excel or PowerPoint with none of its tools listed is not there, nor is the page of a table or a picture. What has no button is still done by its keys, its menu and a drag, and nothing in a file is lost for having no tool here. The step `tools` of the example prints every page with its tools, by id and name, once an Office file is open: `ONE_FILE_GO="wait=2500;tools;quit"`.

## The parts

- **The tools' row** is out on every file that has something for it, and there is no switch for it (`viewer/tools.rs`). At its left end is the button of the panel beside the file, at its right end Rendered and Raw, each only for a file that has it. The tools of every kind are drawn by one thing (`ribbon.rs`), with the same inks for the same purposes, names beside the icons that need them, and one button to the rows under the first. Word, Excel and PowerPoint have pages of them by name, with saving and undo at the left of the names and the page and the zoom at their right. A text, code, a table that is a text, a PDF and a page of HTML have one page and no name (`ribbon::bar`), so all of that is in the one row; a kind whose tools fit a row has no other and no button. What each has is its `Ribbon::sets`: `pane/bar.rs` for the text, the code, the PDF and the page (`reader/tools.rs` for the marks put on a PDF, whose row takes the place of the reader's behind one button at the left end, `ribbon::lone`), `sheet/strip.rs` for the table.
- **The panel beside a file**, Navigation, is one thing in every pane (`panel.rs`): pages or slides drawn small, or headings in words, with a switch between them where a file has both. Whether it is out is kept by the file for a PDF and a Word document, and once for all decks and once for all text. A product whose files have a narrow pane lists them in a place of its own (`Host::navigation`, `Navigation::Apart`): the file then keeps its whole width and has no button for them, the product draws the same lists with `Viewer::navigation` and answers their keys (`ViewerEvent::Navigation`), and what is round that place asks `Viewer::navigating` before it takes a key for itself. A key stopped on its way there is never typed in the filter: gpui types only what no listener stopped.
- **What is done to a file as a whole** (`viewer/acts.rs`) is Save, Export, Undo and Redo, the find, and Rendered and Raw. By default they stand at the ends of the tools' row. A product with a head of its own over the file has them there (`Acts::Apart`): it asks `Viewer::acts`, once the file is drawn, which of them the file has, draws each with `save_button`, `export_button`, `undo_buttons`, `find_button` and `ways_switch` where it wants it, and does from a menu what has no room there with `Viewer::undo` and `Viewer::find`. The rows are then the tools' alone, with no find among them, and a file with no tools has no row: one that has tools only as it is written has the row slide in as it is turned. One still being read has what the last file had, so a head's buttons do not go and come back between two files.
- **How a text is written** stands at the right end of the row of a file shown as it is written, its encoding and its line breaks (`pane/written.rs`), and goes first in a narrow window. Its menu folds long lines or lets them run on (⌥Z, one value for every file: `Kept::unwrapped`), changes the line breaks, reads the file again in another encoding where nothing in it waits to be saved, and saves it in another. A change is written at once where the file has no other, and with the next save where it has. An encoding that lacks a character of the text is refused, and one the file is not written in too.
- **How tall a row is** is one set of sizes for all that stands in it (`Rows`, `office_ui::Sizes`): `Tall` for a window that is the file's, `Slim` for a narrow pane, each row as tall as a pane's head. A size is asked for (`button`, `step`, `field_h`, `words_size`, `by_rows`) and never written where a tool is drawn, or it stands too large in the other.
- **Every menu is the studio's** (`menu.rs`). A right click on words takes the word under it first, with no space after it; on what is already selected it leaves the selection be. A field's menu is the product's to serve (`gpui_component::input::FieldMenu`, with `pane::edit_items` and `MenuDo::anywhere`).

## Making it into another

A file is exported and printed from the viewer (`export.md`). `Host::export` says what a product wants of it, and `ViewerEvent::Made` that a file was made, for the product to say with a press that shows it.

## How large a file is, and where it stands

`size.rs`, one rule for every kind.

| Size | What it is |
|---|---|
| Fit Page, how every file opens | the page 960 points wide, or as wide as the room in a narrower window, and with it as the window is drawn wider or narrower. A text's column is 896, as wide as the words of such a page. A slide is whole in its room as well, one showing at a time. A table is at 100%, and in a room too narrow for its columns as much smaller as brings them in, down to 80% |
| Fit Width, Whole Page | the room's width, however wide; the page whole in the room. They go with the window too |
| a percent | chosen by hand, and nothing but another choice changes it |

The control at the row's right end says the first three by name and the last by its percent. No size is kept with a file: opened again it fits again, a workbook's own zoom included, which stays in the file. ⌘0 is Fit Page. Code, and a text as it is written, fill the window.

A page stands in the middle of the window, under the tabs and the tools, and the panel coming out leaves it there while the two have room side by side (`size::left`). Where they do not, the page is pushed as far as it must be, and the tools go with its middle (`size::aside`, asked by `Viewer::draw` before the row is drawn).

## Rules

- **The pane draws itself with `Pane::sync` and then `Pane::draw`**, in the window's render; whatever is drawn over the sheet sets `Pane::covered` first, or a web view stays over it. `Viewer::draw` does all three: `covered` is the product's own part of it.
- **The panel moves only at a press** (`Panel::turn`). A file opened, a tab chosen or headings read put it where it belongs at once (`Panel::set`). Word had no headings and the one switch was on, so each document opened with the panel closing (December 2026).
- **A zoom by hand goes through `magnet.rs`**: a pinch, and ⌘ and the wheel. Every size is reached, and it holds at Fit Page, at 100% and at the width of the room (a slide holds where it is whole too), with a tap on a trackpad that can. A new pane that zooms takes its notches from `size::notches` and gives them to `Magnet::turn` and names its scroller with `name_zoom` or `name_own_zoom`, or the router takes ⌘ and the wheel for a scroll.
- **What is wider than its room is scrolled across**: a table, a formula, a table in a callout and in a file too large to write in, each says so as it is painted (`scroll::name_side` of the toolkit), and the router gives it the gestures that begin more across than down. A page that zooms goes both ways. The router had them all once, and a wide table could not be moved (December 2026).
- **A row gives way in one order, and nothing comes back as a window is drawn in**: names (`named_of`), the zoom's two buttons (`icons_fit`, `zoom_share`), tools (`shown_of`). Each name goes and comes over a moment and never past the room there is, so a fast drag takes it faster; it wants `BACK` more than it takes to come back, or a window drawn a point to and fro would turn it on and off. The room the zoom's buttons leave is for the tools: a name came back in it, in a window being drawn in (`spare`). The row of an Office file's pages does the same with its own order (`GIVING`, `pages_named`): its names are counted by the room there is with the zoom's buttons gone, for the same reason. How wide a word stands is laid out, never added up letter by letter (`measure`): the sum came out short and a long name lost the end of its last letter (December 2026). Look at it with the step `size=<w>,<h>,<steps>` and a picture every few frames.
- **Whether the rows under the first are out is one value for the product** (`Kept::all_tools`), for every kind of file and every window, written at the press and by nothing else.
- **What shows a page has its middle asked before its tools are drawn** (`Pane::aside`): it steps the panel first, so the page and the tools move in the same frame. A new kind with a page answers there.
- **A gesture stays what it began as**: a flick begun as a scroll does not turn into a zoom when ⌘ comes down in its glide, nor the other way (`scroll.rs`).
- **Under what stands over the window nothing scrolls**: it says so as it is drawn (`Scrollers::over`) and names its own list with `name_over` (`Menus::name`, `Picker::name`, a pane's `name_over`). Emptying the router's list let the wheel through to gpui's own scrollers, and a page went from under its menu (December 2026).
- **Whose a stroke is over a wide table is told from its first points together** (`SURE`), held back and then given whole. Told from one event, a flick down that began a hair across moved nothing.
- **A find with no match asks for no frame** (`TextFind::painted`). It drew the window at every frame for as long as it was open.
- **A web page's find goes by the same figures as every pane's** (`show` in `html_page.js`, `sight.rs`): a change to one is made in the other. Each thing that scrolls round a match is taken there, the nearest first, and a part folded away opens.
- **A web page is kept while its file is open**, out of sight behind another tab, and let go with the file or as it is turned to its markup (`html_web_sync`). Changed on the disk it is read again where it stands. Its size is its own (`page_zoom`), never the words' setting, and what the app asks of it goes through `html_page.js`.
- **A link's `#part` is looked for in the headings** (`head_of_part`): an address given in the file, then GitHub's rule, then Pandoc's. One in another file is gone to once that file is laid out (`go_once_open`, `part_go`).
- **What a file is read in is made as it is first drawn**, after its tools were asked of it: `Viewer::draw` asks for one more frame then. A PDF with a password, which says nothing more until it has one, stood under a bare row now and then (December 2026).
- **The crate reads no setting and writes no file but the drafts, the words taught and what it fetched**, all under the product's folder.
