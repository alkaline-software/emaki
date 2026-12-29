# The deck

A PowerPoint file in its pane: the slides at the left in the panel every pane has (`panel.rs`), small or by their titles, the one chosen in the middle, its notes under it, the pages of tools over it (`ribbon.rs`), and the show. `.pptx`, `.pptm`, `.ppsx`, `.ppsm`, `.potx` and `.potm` open in it, and it writes each back as what it is. `.ppt`, `.pps` and `.pot`, PowerPoint's until 2007, are read and saved as `.pptx`.

## What does what

DeckCraft (`deckcraft-engine` and the crates under it) holds the deck, the selection and the history, takes the pointer, lays words out and draws slides. Every change is one of its commands by its id (`DeckPane::run`). Ours is the rest:

| File | What it is |
|---|---|
| `deck.rs` | the pane: reading, saving, typing, the clipboard, the keys, the notes |
| `deck/old.rs`, `deck/old/` | a `.ppt` read as the `.pptx` it would be: its records, words and their styles, and shapes |
| `deck/stage.rs` | the slide in the middle: what is drawn over it, the pointer, the input method |
| `deck/slides.rs` | the slides at the left |
| `deck/ghost.rs` | what comes next, in gray after the caret, and what the notes and a comment send (`editor.md`, What comes next): `Seen::deck` is the deck the slide is drawn from while there is any, and a point of the slide goes through `under_gray` and `over_gray` |
| `deck/tools.rs` | the pages of tools (Home, Insert, Design, Transitions, Animations, Slide Show, Record, Review, View, and one for a shape, a picture, a table, a chart or a clip that is chosen, and for a master), what each tool runs and what it asks |
| `deck/more.rs` | the rest of Home, the Review and View pages, and the galleries: bullets, numbers, themes, gradients, a shape's and a table's styles, transitions, animations |
| `media.rs` | clips played, heard, measured and recorded, by AVFoundation; it knows no deck. A picture of a moment, and the frames as they play |
| `deck/clips.rs` | video and sound on a slide: put there, trimmed, faded, begun, looped, hidden, and their page of tools |
| `deck/inks.rs` | the Draw page and the ink of a slide, a host of `ink.rs` (`ink.md`); ink is an object of its own in the file |
| `deck/things.rs` | the shared parts on a slide (`parts.md`): icons, equations, diagrams, 3D models, a picture's background taken out, the thesaurus and the accessibility check |
| `deck/show/hand.rs` | the hand in the show: pens, highlighter, eraser, laser pointer, and what is kept of it at the end |
| `deck/setup.rs` | the Slide Show and Record pages: how the show is set up, custom shows, timings and narrations, and the subtitles' settings |
| `hear.rs`, `hear.swift` | what is said, as words and in another language, by the system on this Mac alone; it knows no deck |
| `deck/show/captions.rs` | the subtitles in a show: the lines, where they stand and how they look |
| `deck/sections.rs` | sections, in the list and on Home |
| `deck/masters.rs`, `deck/design.rs` | the slide master and its layouts, the notes' master and the handouts', edited as slides are; a design brought from another deck |
| `deck/view.rs` | ruler, gridlines, guides, the sorter, the notes page, the outline |
| `deck/moves.rs` | the animation pane, a slide's moves seen before the show, transitions' sounds, a path drawn by hand |
| `deck/puts.rs` | objects, slide zooms, screenshots, slides of another deck, and what a press or the pointer does |
| `deck/photo.rs` | a picture's color, artistic effects, compressing and cropping to a shape |
| `deck/ready.rs`, `deck/pen.rs` | a chart's ready layouts and colors; a table's lines by hand |
| `deck/strip.rs` | what the tools say of the selection (`Look`), the cards they drop, and what the foot says: the slide, the size, a hidden slide |
| `deck/cell_fx.rs` | a table's effects: the bevel of its cells, its shadows and its reflections |
| `deck/ground.rs` | the four variants of the theme and the twelve background styles, both of a slide's master |
| `deck/cells.rs` | cells of a table chosen together, Tab among cells, and rows and columns put in and taken out round joined ones |
| `deck/within.rs` | one shape of a group: chosen, carried, sized, ordered, copied and taken out |
| `deck/crop.rs` | a picture cropped by the marks on it |
| `bring.rs`, Word's too | a picture's file made one PowerPoint opens, the right way up |
| `deck/draw.rs` | slides as pictures, off the main thread |
| `deck/place.rs` | where words stand, in a cell and in a group too; the find's places |
| `deck/find.rs` | the find's card, the places marked on the slide and in the notes, and putting other words in their place |
| `deck/faces.rs` | faces for Chinese, Japanese and Korean letters |
| `deck/keep.rs`, `deck/xml.rs` | the file: a save changes in it only what was changed |
| `deck/chart.rs` | a chart changed in the part its file has, and the workbook its numbers are in |
| `deck/titles.rs` | a chart's titles written over on the slide |
| `deck/show.rs` | the show and the speaker's window |
| `office_ui.rs` | the parts every Office strip shares; it knows no deck |

## The keys

In a table: a drag from a cell to another, or ⇧ and a press, chooses the cells between; ⌫ empties them, Tab goes to the next cell and past the last makes a row. An arrow at the edge of a cell's words goes into the cell beside it, and with ⇧ chooses both. ⌘A chooses the cell's words and then every cell. Another app's words keep their looks (`deck/formatted.rs`): bold, links, lists by level in the layout's own bullets, a heading as bold words, and a table as one of the slide's. Words with tabs in them, as a sheet copies its cells, are pasted a cell each. On the slide: arrows move what is chosen by 6 points and with ⌥ by 1, ⇧ and an arrow size it about its middle by a tenth and with ⌥ by a hundredth, ⌘K links it, Tab goes to the next shape, ↩ or typing writes in it, Escape goes out of the words, then out of the shape, from a shape of a group to the group first, and puts back what is held with the pointer. With nothing chosen, typing goes into the slide's first empty place for words. A second press on a group chooses the shape of it that is there, and a third writes in it. A picture's Crop puts marks on it, and Return, Escape or a press beside it ends that. ⌃↩ goes to the next of those places, and past the last makes a slide. ⌘D copies it beside itself, ⌘] and ⌘[ bring it forward and send it back, with ⌥ all the way, ⌥⌘G groups and ⌥⇧⌘G takes a group apart. Among the slides: arrows, ⇧ and ⌘ to choose several, ⌘↑ and ⌘↓ to move them, ↩ for a new one, ⌘D, ⌫. The show: F5 or ⇧⌘↩ from the first slide, ⇧F5, ⌘↩ or ⌥⌘P from this one, ⌥F5 the speaker's window alone on one screen; in it → ↓ Space N ↩ PgDn and a click go on, ← ↑ P ⌫ PgUp and a right click go back, Home, End, a number and ↩, B or `.` black, W or `,` white, Escape ends it. ⌘P takes a pen, ⌘I a highlighter, ⌘E the eraser, ⌘L the laser pointer and ⌘A the arrow; ⌘Z takes back the last stroke and E all of the slide's. J turns the subtitles on and off. Escape puts a tool down first, and at the end the person is asked whether what was drawn is kept.

## The pages of tools

Each has what the tab of its name has in PowerPoint, in its groups; what is reached for most is first, since the first row is all there is while the rest is folded.

- **Home and a table's page are icons alone**, as PowerPoint has them: thirty tools and more that a person knows by sight. The other pages are a few things to do, and have names.
- **What asks for more of one thing is under that thing.** A gradient, a picture and how much shows through are rows under the colors of Fill, the dashes and arrows under Outline's, a bullet's color and size under the bullets. A row that begins with `go:` drops the next card or menu where the first one stood (`stand_in`, `drop_rows`), so nothing on the page moves.
- **A menu ticks what is so**, and a press on what is ticked takes it off: an effect, a brightness, a time after which the show goes on.
- **One card serves two pages.** Fill on Home and on a shape's page drops the same card. Each tool has an id of its own, for two pages are drawn at once as one goes and the other comes, and `stand_in` says which one the card is under.
- **A table's cell is not a shape.** Where its words stand, which way they run, its margins and its lines are the cell's own, which the engine's `format.` commands do not reach: `each_cell` and `edged` write them. A line between two cells is written in both.
- **Copy, Cut and Paste act on the side the keyboard was in** (`from`): a slide chosen in the list is what they copy, though a press on a tool brings the keyboard to the slide.

What PowerPoint has there and this does not: a sound recorded onto a slide, Ink to Math, and Cameo.

## Rules

- **The engine's own file is never saved over one there.** It writes a package from what it knows, and macros, SmartArt, a chart's workbook, threaded comments and every extension would be gone. `keep.rs` has the engine write a changed slide twice, as it was and as it is, and puts the difference into the slide's own XML. Parts nobody changed are copied byte for byte. Only a new deck, and one whose slides could not be told apart in its file, are written by the engine, the second under another name alone.
- **A design goes into the masters' own parts** (`Work::masters` in `keep.rs`): of the theme, the master and its layouts, only what the change made different is written. A deck whose masters or layouts are not the ones it was opened with is refused.
- **The work of every tool is in the file.** A new tool gets a line in `what_the_tools_do_is_saved_and_read_again` (`keep.rs`); `every_command_named_is_one_of_the_engines` finds an id misspelled.
- **What a save made is read back before it is written** (`same_words`): a slide that did not come through is written whole by the engine, and if that does not either, nothing is written.
- **The masters in the window have faces the file does not.** `faces::dress` names a family for each script in the theme as it is held, so bold Chinese is bold. Where Office is installed that is Microsoft YaHei, as in PowerPoint, and its Light beside a Light. A theme's own East Asian face is left empty, for the engine to tell that nothing was named. A new deck is written with `DeckPane::masters`, the ones it had before.
- **A text made to fit is saved at the size it is drawn in** (`fitted` in `keep.rs`). PowerPoint draws it at the size the file says and fits it again only when it is edited there. A shape nobody changed keeps what the file says.
- **A copy of a slide remembers its slide** (`Born`), so its chart and its extensions are copied in the file too. A slide taken out, saved, and brought back by undo has only what the engine knows of it.
- **A chart is changed in its own part** (`chart.rs`): the engine's commands drop its XML (`Chart::raw`), and with it the sizes of its letters and its workbook. `tended` in `deck.rs` puts what was done into that XML, and `Writer::charts` into the file's part, its places in the workbook and the workbook's cells. A new chart is given a workbook, or PowerPoint has no data to edit.
- **What stands alone in an element is changed for another** (`ONE_OF` and `slide_parts` in `keep.rs`): a file says the window's black where the engine says its number, and a transition by itself where the engine wraps it. Both left in, PowerPoint repairs the file. `twice` in its tests looks for it after every tool.
- **A save is Ok when it is written, or will be by the one running** (`write` in `deck.rs`): a save asked for while one is written follows it, and Save As and a closing window wait for it. A Save As that answered before it wrote closed the tab.
- **A copy is mended after the engine makes it** (`tended`, `tie_new`, `in_place`): copied in the order the deck has whatever order it was chosen in, a slide's background and its layout's kind with it, and its lines and animations on its own shapes.
- **A joined cell covers others, and nothing is written in those** (`cells.rs`): Tab goes past them, and a row or a column goes in or out through `Lines`, which joins the cell again. The engine's own commands break it.
- **What a card of fields is filled with reads back as it was** (`quoted`, `row_of` and `named` in `tools.rs`): a number is written whole and a name with a comma in quotes, and Done with nothing touched does nothing.
- **A picture is known by its `Arc<Slide>`.** The engine makes a new one of the slide an edit touches and leaves the rest. Anything that clones every slide draws every slide again.
- **Escape and Tab are bound, in the deck's own contexts.** The window binds both, and a key that is bound reaches no `on_key_down`.
- **A press is let go in `on_mouse_up`, never only in a listener a drag's frame puts up.** A quick click is over before there is a frame with the press in it.
- **The view moves by `sight.rs`'s rule** (`bring` in `stage.rs`, `list_jump` in `slides.rs`): the find, a number, a link and an undo jump, the caret and the arrows go no farther than they must, and ⌘A and a format move nothing, on the slide and among the slides. Where a place is comes by sum (`stands`): what was last drawn may be another slide at another size.
- **A section is made with its name** (`Unmade` in `sections.rs`): Escape in the name puts the deck, the selection and the steps back as they were before it, and made and named are one step of undo.
- **A step done again goes to the slide it changed** (`came_back`). The engine keeps with it the selection from when it was undone, which may be on any slide, and the change was out of sight.
- **Escape in a drag takes back the engine's `interaction`** (`drop_drag`). Left open, nothing done after it was a step to undo, and the next undo took away the step before the drag.
- **A box of words left empty goes** (`leave_box`), with the step that made it. One that is empty in the file stays: looking at a deck changes nothing in it.
- **What is typed or put over words looks as the first of them did** (`write_over` in `place.rs`). The engine's own typing takes the look of what stands before them.
- **A picture, a table and a chart go into the slide's empty place** (`free_place`), and what stood there goes. A picture keeps the place's `ph`, so the layout still moves it.
- **A shape of a group is done to through `within.rs`** (`done_in`). Its box is in its group's points, which the engine takes for the slide's: moved by a command as it stands it goes too far or not far enough. The group is given the slide's points first, which draws the same, and its box is put round its shapes after. In a group that is turned they are left where they are.
- **A picture goes through `bring.rs` before it is in a deck.** Neither PowerPoint nor the engine reads which way up a photo is, and a HEIC, a WebP or an SVG put in as it is shows nothing.
- **A crop cuts the frame with the picture** (`framed` in `crop.rs`). The engine's `picture.crop` changes the part shown and leaves the frame, and the picture is drawn out of shape.
- **The end of a line in Chinese is the next line's beginning as well** (`line_side`). ⌘→, a press and the arrows say which of the two is meant, and the caret is drawn there; a place alone does not.
- **The engine's pointer knows a slide's own shapes.** Words in a table's cell and in a group go through `own_words` and `into_words`, whose place is worked out in `place.rs`.
- **Letters typed one after another are one step of undo**: `put_words` takes off the step the engine made. What is changed by several commands goes through `one_step`.
- **The caret is as tall as its letters** (`place::caret`), and the selection as tall as the line.
- **Spelling is checked on the slide showing** (`deck/proof.rs`), paragraph by paragraph, less the words in a monospaced face. A picture of a slide elsewhere has no marks.
- **Formatting chosen with the caret between words waits** (`pending`) for the next words typed; the engine has no such thing.
- **An input method's letters are in the deck until they are decided on**, and the deck, the selection and the history from before them are put back first (`take_back_composing`).
- **`<NAME>_SHOW_WINDOW=1` for a script that begins a show**, or it covers the person's screen. `drag=x,y,x,y` drags (a fifth word, `hold`, keeps the button down), `compose=` gives an input method's letters, `saveas=` saves with no panel. ⌘C in a probe writes over the person's clipboard.
- **Files of other programs are tested where they are**: `FILE_VIEW_DECKS=<path>:<path> cargo test -p file-view decks_of_other -- --nocapture` changes a word in every slide of each and prints the parts that differ. `FILE_VIEW_DECK=<path> cargo test -p file-view a_deck_to_look_at` writes a deck with a shape, a picture, a table and a chart, to look at the tools' own pages.
- **A deck keeps the kind of comments it has** (`threads` and `said` in `keep.rs`). One with PowerPoint's earlier kind goes on with it, which has no place for a settled one, so Resolve is not offered there. Every other is given today's (`ppt/comments/modernComment_*.xml`, `ppt/authors.xml`), and a comment that stays is left as it was written.
- **A picture's outcome is beside the picture as it came** (`photo.rs`), each in a part of its own. A change is made from the one that came, off the main thread, and the last one asked for is the one put in.
- **A clip that says a press plays it is no link** (`under` in `show.rs`): its own timing has what the press does.
- **While a master is edited the session holds two decks** (`Mastering`). `whole()` is the person's, which is what is saved, kept as a draft and exported.
- **The masters of notes and handouts are a deck of one sheet** (`Which` and `paper_opened` in `masters.rs`), as large as the file's notes. One that was only looked at is not put into a file that has none.
- **A thing the engine knows none of is `ShapeKind::Opaque`** with its own XML and its picture (`things.rs`, `inks.rs`): what a file has is told apart as it is opened, and what is not touched is saved letter for letter.
- **A diagram goes into the file without the studio's layout, style and colors** (`thin` in `things.rs`). PowerPoint lays a diagram out by the definition in the file and never by the drawing beside it, and with a short one of ours all 88 layouts came out as six kinds of plain box. With none it takes its own by the id the data gives, and writes that in when it saves. `every_layout_to_look_at` writes a deck of all of them (`FILE_VIEW_PIECES=<a folder>`).
- **A transition in perspective is drawn in strips** (`slanted` in `show.rs`): the renderer draws boxes alone, and strips 3 points wide make the slant.
- **A table's effects are PowerPoint's own numbers** (`cell_fx.rs`), read out of files it saved with each. A shadow and a reflection are the table's, of the cells with something in them and never of the words; a bevel is a cell's, drawn over the lines round it. How the twelve are lit was measured in PowerPoint's pictures (`vendor/deckcraft-render/src/bevel.rs`). To lay ours beside PowerPoint's: `FILE_VIEW_SEE=<a deck> FILE_VIEW_SEE_AT=<a folder> cargo test -p file-view beside_powerpoints`.
- **Subtitles are heard on this Mac alone.** The system's transcriber (`SpeechTranscriber`, macOS 26) and translator have an interface in Swift only: `hear.swift` is all the Swift there is, built by `build.rs`. Where it cannot be built or the machine has none, nothing says a word of subtitles (`hear::ready`). They need the microphone's permission and no other: the system's question about speech is for the recognizer that sends what it hears away.
- **The microphone is asked for at a press**: Always Use Subtitles, or J and the hand's button in a show. A show that begins with subtitles and has no leave says so and asks nothing.
- **A script never opens the microphone.** `<NAME>_SAYS="Settled words.|~words that may change"` gives a show its words by hand, and `<NAME>_HEAR=<a sound file>` has the machine write down a file. `FILE_VIEW_HEAR=<a sound file> cargo test -p file-view a_sound_is_written_down` tries the machine alone.
- **How subtitles look is the system's setting for captions** (`sys::caption_look`), which holds for every caption on the Mac; the row for it opens the system's pane. Where they stand and the languages are kept for every deck (`host::Subtitles`), as PowerPoint keeps them with itself.
- **A new deck is written plain and then written over** (`plain_of` in `deck.rs`): comments and things of other programs go into the engine's file by `keep.rs`, as into any.
- **A probe never records.** `media::ask` puts up the system's question; the Record page's tools are not pressed by a script.
- **The wheel turns a slide a stroke** (`scroll::Turns`), as PowerPoint does: a notch, a small scroll and a long flick are each one slide. A slide drawn larger than its room scrolls, and is turned by the list or the keys.
- **A chart's titles are written over on the slide** (`deck/titles.rs`): two presses on one, or one where its chart is chosen already, or its tool, which makes one where there is none. The slide is drawn from a copy of the deck with the words in it. Where they stand is worked out as `deckcraft-render`'s `chart.rs` does it, which says it to nobody: a change there is made here too, and `a_title_is_found_where_it_is_drawn` holds the two together.

## As PowerPoint has it

Slides were compared with PowerPoint 16.118's own PDFs and window: every shape, table style, chart, SmartArt, quick style and layout the tools make. The rules are in `vendor/deckcraft-*/UPSTREAM.md` and marked where they are in the code. The ones met most:

- A line is 1.2 times its largest letters, whatever the face. A text made to fit goes down fixed steps, letters first by 7.5 parts of 100 and lines by a tenth and then a fifth.
- A table's style is a number, and a number PowerPoint does not know is a plain black grid. A side with no line has to say so.
- A shape's words with no place said are at its top. A chart that says nothing of its look is black at 10 points. So what we make says all of it.
- Two colors in a gradient lean to the light, three or more do not. A pattern is 8 points by 8. A blur is a third of what the file says.
- A face that is not here is set as PowerPoint sets it (`docs/word.md`, A face that is not here): by its `charset`, then its name, then in Calibri.
- Chinese in a run that names a Latin face alone is in the theme's face, or in the run's own if the theme names none and the face has Chinese in it. A space beside it is Latin.

Apart still: the pictures on action buttons, the size of an arrow's head on a hairline, and a chart's marks in its legend and the step of a scatter's axis.

- **A deck has no variants of its own in it.** PowerPoint keeps a theme's four beside the theme, never in a presentation: the theme on a light ground and on a dark one, each with its accents in two orders. `ground.rs` makes them so from the deck's own colors. A background style is `p:bgRef` 1001 to 1003 with `bg1` or `bg2`, and `p:clrMap` changed over for the two dark grounds; choosing one takes a slide's own background away, as PowerPoint does.
- **What is a picture of letters is drawn again when the theme's light and dark change** (`things::redrawn`): an equation's, and a graphic whose colors are the theme's by name.
- **Hide Ink** is the window's and the show's (`DeckPane::drawn`), and nothing of it is in the file. Taking up a pen shows the ink again.

## What it does not do

A transition whose pieces turn in the plane (a few of the shattering ones) has them upright. A diagram whose layout is none of the 88 is shown and carried, and its words are changed in PowerPoint.
