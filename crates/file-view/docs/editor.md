# Editors

Two editors share one text: the code editor's (`EditorState`, the toolkit's, vendored), which a save writes. The rendered editor (`live/`) hands each change to it at once, so the dot, undo across a switch and saving are the same either way. Each keeps its own history while the other shows; what was changed in the other is one step in it.

## The rendered editor

A note's editor, made to take in a whole file. A span's marks hide unless the caret is in them. What it does not draw itself is a **piece** (`pane/doc.rs`): the reading view drawn over the piece's lines, which opens to its source at a press. Pieces are a YAML header, a picture, a footnote, HTML, a fenced div, and any paragraph with a formula; in Quarto also references, shortcodes and attributes.

- **Formulas** are in every markdown file and in LaTeX and Typst (`has_formula`, `formula_blocks`). A dollar sign opens one by Pandoc's rule, so `$5 and $10` is two prices. A LaTeX or Typst paragraph is written as markdown by itself, so a macro of the preamble's is not known in it. MiTeX's table of commands names some symbols as Typst named them before 0.13 (`diff`, `angle.l`); `math::spec` gives them their names now, and the copy in `vendor/mitex` writes with the table it is given. One old name and Typst sets nothing of the formula.
- **Code among a LaTeX or Typst file's words** that the editor does not draw is hidden when it makes room or rules (`\noindent`, `#h(4pt)`, `TYPST_LAYOUT`) and shown as written, quiet, when it has words of its own (`\SI{14}{\hour}`, `#station("K1")`): hidden, they would go from the sentence.
- **GitHub's alerts** (`> [!NOTE]` and its kin) are drawn with the bar and the title in the kind's color (`markdown::alert_color`), the brackets hidden as a span's marks are.
- A piece's height is known once it is laid out, and may change when its picture comes in: it asks for another frame with `request_animation_frame`. A `notify` while the window is drawn is dropped, and the picture stood over the words under it.
- Past 256 KB (`DOC_MOST`) a file reads as it reads and is written raw.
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

## The tools' row

`pane/bar.rs` says what the row holds, by `Pane::tool_set`, and `pane/tools.rs` does the work; `ribbon.rs` draws it (`viewer.md`). A tool the language has nothing for is left out (LaTeX has no lists here), and one with nothing to act on at the caret is pale. On raw prose a tool is run on a rendered editor held for it and the difference is put in the code editor (`Pane::make`), so one way of making a list serves both.

What is put in on lines of its own is a `Block` (`live/editor/making.rs`): code, an equation, a rule, a callout (Quarto's `:::` in a `.qmd` or `.Rmd`, GitHub's `> [!NOTE]` elsewhere) and a footnote, whose mark goes after the word the caret is in and whose note goes after the last line, with the caret in it. Tidy Up is the formatter a save uses, run where the text stands and with no save (`Pane::form`); it is there for a language that has one, whether a save formats it or not.

## Keys

Sublime Text's on a Mac and off one (`sublime.rs`). In the rendered editor ⌥ goes and erases by the word and, up and down, by the paragraph, ⌘ by the line and the text, and ⇧ selects with each; off a Mac Ctrl does what ⌥ does. In the raw editor Cut and Copy with nothing selected take the line, and Paste puts it over the caret's. Those a person may change are `shortcuts.rs`'s commands, kept in `config.json` as `app.shortcuts`. ⌘B is bold where the rendered editor has the keyboard and the sidebar elsewhere.

## Spelling

Every document that can be written in is checked: markdown, Quarto, LaTeX, Typst, plain text, Word, Excel, PowerPoint and tables. English is Harper's, other languages the system's checker's (`check.rs` in `file-core`), and a mark is a wavy line, red for a spelling and blue for grammar, with the corrections, Learn Spelling and Ignore on the right click. `proof.rs` holds what the panes share: the words learned and ignored, a block of text with its answers kept by what it says, the marks of a pane, and the menu.

- **Code is never checked.** In a format that is drawn, code is what is set in a monospaced face (`office_faces::monospaced`): a run, a paragraph or a cell. In plain text it is what the marks say: backticks and fences, a header, `\verb`, `\lstinline`, `verbatim`, Typst's raw text. A file of code is not checked at all. The code is blanked in a mask as long as the text (`Block`), so a place in one is a place in the other.
- **A line that goes on is one with the last.** The newlines within a paragraph are spaces in its text and its mask both, or the first word of a wrapped line is marked for having no capital.
- **A piece draws its own words** (a paragraph with a formula, a callout, a footnote), so its marks are handed to its text view as words (`mark_pieces`, the toolkit's `TextWaves`). A right click on one opens the piece at that word, and the menu is the lines' own.
- A text too long to be written in as it reads is not checked.

## Rules

- **A turn from one side to the other keeps the caret, the undo and the place read** (`pane/turn.rs`): the caret's line, or the first in view, stands at the same height after it. The rendered editor (`DocCanvas`) and the raw one are kept while the other shows; dropped at a turn, they took their undo with them. HTML, a notebook and a long document have no line to tell, and each side keeps its own scroll.
- **What is written to the raw editor from elsewhere says where its caret goes** (`carry_edit`, `carry_caret`): a caret left at its byte is in other words after the change, and what is typed next goes there.
- **A side that is written in has the keyboard when it is turned to** (`focus_land`), of every kind, and not before the file is read.
- **A press that gives the keyboard to something inside the pane ends there** (`prevent_default`), or the pane, which the press goes on to, takes it.
- **A character is measured as it is laid out** (`TextSystem::layout_width`): Chinese in a monospace face takes two cells, and measured at its own width a line of it ran out of the pane.
