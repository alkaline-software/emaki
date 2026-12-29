# Files

A file open is a `Pane` (`src/pane.rs`): one entity a file, kept whole while another shows, so its place, its history and what was typed are there when it is back. It tells the window what it asks of it with a `PaneEvent`.

## A program without all of it

Everything is in by default. What a product has no use or no room for is a feature it leaves out: `office` (the panes a document, a workbook and a deck are written in), `formatters`, `parquet` (Parquet files are said not to be shown), and `languages` (the grammars of C#, Scala, Fortran, Haskell, Julia, Objective-C and OCaml, and those fetched, with the WebAssembly runtime they need; code in one of them is plain then). The last two are 55 MB of a program.

## What a kind shows as

`body_of` and `read_file` in `pane/body.rs` make a `FileBody`:

| Kind | Rendered | Raw |
|---|---|---|
| Markdown, Quarto, R Markdown, LaTeX, Typst | the rendered editor (`docs/editor.md`), written in as it reads | the code editor |
| CSV, TSV | a grid, written in (`sheet.rs`, `docs/sheet.md`) | the code editor |
| HTML, XHTML | the system's web view, XHTML as XML where it is well formed (`html_web::page_mime`) | the code editor |
| Notebook | its cells, written in as they read (`editor.md`, A notebook) | its JSON |
| SVG | | the code editor |
| Code and other text | | the code editor |
| Word, RTF, ODT | pages, written in (`word.rs`, `docs/word.md`) | |
| `.doc`, `.dot` | pages, written in, saved as `.docx` | |
| Workbook, Parquet | the same grid, calculated and written in | |
| PowerPoint | its slides, written in and presented (`deck.rs`, `docs/deck.md`); `.ppt`, `.pps` and `.pot` saved as `.pptx` | |
| PDF | pages in a pane of their own, marked, filled in and put in order there (`reader.rs`, `docs/pdf.md`) | |

A LaTeX or Typst file's rendered view is drawn from its markup; nothing is compiled.

## Reading

- A file is read off the main thread and waited on for `READ_WAIT` (24 ms), so nearly every file is in the tab's first frame.
- The languages of the code in it, and the face code is set in, are made ready on the same thread (`colors_ready`, `fonts::Shaper`): the first frame did both, a tenth of a second for the first file of a run.
- Text in another encoding (UTF-16, GB18030, Shift JIS, Big5, EUC-KR, Windows-1252) is read and is saved as it was (`coding.rs`). Nearly every pair of bytes is a character of GB18030, so the other three of Asia are looked for first, by what only their texts are full of: kana, and the commonest characters. UTF-16 with no mark at its head is told by where the zeros of its plain letters stand (`wide`).
- A long thing draws what is in view: a PDF's pages in squares (`docs/pdf.md`), a deck's slides (`docs/deck.md`), a grid's cells (`docs/sheet.md`), the tree and the headings (`in_view`).
- **The system tells of a change to the file showing** (`watch.rs` in the core): changed on the disk with nothing typed here, it is read again; changed with something typed here, that is said at the foot (`pane/disk.rs`); moved, its tab follows it (`follow.rs`); gone, its words stay, each looked at again 400 ms later first. It is looked at too when its tab is shown and when the window comes to the front, since a folder on another machine tells of nothing. Nothing runs while nothing changes.
- Git's marks are asked for again only when git's index is another file or the text is another.

## Rules

- **A file's line breaks are its coding's** (`Ends`): a file that writes all of them `\r\n`, or `\r`, is plain in both editors, in a draft and to a formatter, and is written back with its own. One that mixes them, and a table, keep each as it is: only the lines written in change (`coding::keep_ends`). One letter typed in a Windows file rewrote every line of it, or parted a `\r` from its `\n`.
- **The encoding is guessed once, as the file is opened.** What is on the disk after a save is what was written (`written_view`), never read and guessed again: a French file became Chinese at its second save.
- **UTF-8 with broken bytes in it is shown and read only**, with the reason under it. Read as Western, one Chinese character typed in it wrote all the others down wrong for good.
- **What was typed shows, whatever became of its file** (`Pane::keep_words`): gone, moved or no text any more, the words are in the editor with the unsaved mark, and a save writes a file that is gone anew and asks before it goes over another.
- **A file not where it was is looked at again before it is followed** (`went`): a program that keeps a backup moves the old file aside and writes a new one, and the tab went with the backup. The handle held on a file is opened anew when another file is at its path.

- **Nothing typed is lost.** A tab, a window and the app ask before they close over a pane that is `dirty`; asking is the product's. What is typed in any pane is written to `state/drafts.json` a second after it is typed (`drafts.rs`), and a product puts it back in its panes at the next launch (`drafts::load`). A Word document, a workbook, a deck and a PDF are drafts too, each a whole file of its kind in `state/drafts/` that the list names (`Typed::Office`, `copies`): the engine writes it as a save would, off the window's thread, from a snapshot that shares what has not changed. After a crash that copy is read in the file's place and the file keeps its path and its unsaved mark.
- **Every kind says each change** (`PaneEvent::Changed`), since that is what a draft is written after. A Word document's was let be where the others' was told on, and what was typed in one was written only when something else in the window spoke: ended by force, it was gone (December 2026). A new kind is tried by ending the app with changes in it.
- **A text over a megabyte is a draft in a file of its own too** (`APART`, `Draft::apart`), since the list is written whole each second someone types in any file. While it rests, a table's words are not even put together (`Draft::rests`).
- **A draft of its own rests as long as it took** (`rest_after`): a twentieth of the time at most goes into writing copies, four megabytes a second at most, two minutes at the longest. A letter is a second behind what is typed; a long document of photographs, or a table of 100 MB, may be some seconds behind. A file saved since the last copy waits for nothing.
- **A copy goes when no row names it** (`sweep`), except one a draft in memory still holds and one of another copy of the app that is running. One that could not be read back is kept as `state/drafts/unread-…` and the person is told where; nothing takes it away. A workbook that opened with a password has no draft, since its copy would open without one.
- **A file another program changed is never written over unasked** (`pane/disk.rs`, `Pane::stopped`; December 29, 2026). "Changed on disk" stands at the foot from the moment it changes while something here is not saved, and a press on it, or ⌘S, asks in a card over the window which version is to be kept: mine under another name, which is what ↩ does since neither is lost by it, mine over the disk's, or the disk's. It was a notice whose second ⌘S wrote over the other version, and many people press ⌘S twice from habit. While the card is out ⌘S does nothing. What may be written over is the version the person was told of: changed once more since, it is asked about again. The disk's taken is one step of undo in a text, so what was written here can still be had back. Asked on the way to closing or quitting, the answer goes on with that (`PaneEvent::Saved`), and another name is asked for with `PaneEvent::SaveAs`. A file only touched, with the words it had, is asked about by nobody (`same_words`), and a note that writes itself down joins the two (`pane/itself.rs`).
- **A file that is gone keeps its tab** (`Pane::on_disk`, `OnDisk::Gone`; December 29, 2026): its words are on the screen, the foot says "No longer on disk", and the product marks its tab. It closed by itself before, and a branch changed and changed back in git took the tab along. Back on the disk it is read again. ⌘S writes it where it was, its folder too where that went (`put_back`): one with no changes from what the system still has of it, byte for byte, with the time it had. It is not asked about as it closes, having nothing in it that was not saved.
- **A new file is on the disk before a word is in it** (`fresh.rs`): the product asks for its place, an empty file of its kind is written there, and that is what opens. A page with no file under it is what people wrote in for an hour and lost. A tab with no path is only one that an earlier version left as a draft (`untitled_path`).
- **A kind that is read and not written is saved as the kind that took its place** (`Pane::written_as`): `.doc` as `.docx`, `.xls` as `.xlsx`, `.ppt` as `.pptx`. It is changed like any other, and a save asks where the new file goes; the old one is never touched.
- **`.dot` and `.pot` are told by their bytes** (`ole::is_file`): Office's templates before 2007, or a graph's and a translation's text.
- **Pictures, video and sound are no kind of file here** (`kinds::MEDIA`, `is_media`): none is opened or offered, and a file browser given `kinds::opens_name` draws them pale with every other kind that is not opened. A product that shows them shows them itself. What reads them stays, for the ones inside documents, and is marked where only a document uses it.
- **A deck opens at its first slide**, wherever it was left: it is opened to be shown, or looked through from the start (the owner's decision, December 29, 2026). In a window that stays open its slide is kept while another tab shows.
- **Every other file opens where it was left**, after the app was started anew too (`left.rs`): a text at the first line in view and its caret, as written or as it reads; a document at its page and caret; a workbook at its sheet, cell and first cell in view; a PDF as `reader/places.rs` has it, where all of them are kept. A line is known by its number and its words, so a file changed since opens at the nearest place that has them. A pane says where it stands and how it goes back (`Leaves`) and calls `left::keep` as it is drawn.
