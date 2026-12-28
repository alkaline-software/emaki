# Optimization

About keeping Emaki fast and light: how an optimization pass is done, the rules passes have left, and the log of every pass, which is what makes the next one incremental. The frame rules (the window's clock, kept views) are in `docs/window.md`, Frames.

## Rules

- **A pass follows every round of changes.** Once a set of updates is in, a pass looks at them before the next set begins, since what is new is where waste comes in. Its measure is the computer's work: as fast as it can be, and nothing computed, copied, read or woken for that is not used.
- **A pass has three aims:** the best speed; the least use of the computer (CPU, memory, power, wakeups, disk, network, processes); and nothing the app does lost. The third is never traded for the other two: a change that saves time and changes what a person sees or can do is not made.
- **Measured before and after.** A stopwatch in a copy or a throwaway test, taken out when done, timing the real call the same way twice. The first guess is often wrong. The numbers go in the log.
- **Incremental.** A pass starts from the log's last entry and looks only at what changed since the commit that entry names (`git diff <commit>..`), plus anything an entry left for later. A product with no log gets a pass over everything. A pass that is not logged did not happen as far as the next one knows.
- **Nothing slow is asked while a frame is built** (`docs/window.md`, Frames), and that includes what a row asks for: a row's call runs once a row a frame, so a list of 300 rows at 120 frames a second makes it 36,000 times a second.
- **A lookup a row makes at every frame is answered from memory.** A small file the window reads per row (`state/remotes.json`, a remote's `probe.json`) is held in memory (`remote::kept`, `remote::probed`): this process's own writes go into the memory as they go to the disk (`remote::save`, `remote::keep_probe`), and the disk is looked at no more than every half second (`LOOK_AGAIN`), for another process's write. A read that answers with a shared list (`Arc`) copies nothing; `find` copies one remote, not the list.
- **Whether a folder is there is asked of memory while a frame is built.** The home page's projects and the opening panel's Recent ask it of each folder at every draw: a remote's from its saved devices (`remote::is_there`), one here from what the disk said less than a second ago (`Workbench::folder_there`). A remote's folder is never looked for on this disk, and whether an "@" names one of its files is asked of a set of its list's paths, made once as the list comes (`files::path_set`), not of a walk of the list.
- **What a row asks of its list is not a walk of the list.** A row's place among the rows is found only where it is needed (a chosen row, for whether the rows beside it are chosen), and what is counted to key a cache is counted, not built: in a folder of 3,000 rows, a walk a row was millions of comparisons a frame.
- **News of one session is a look at each in memory.** Every row an agent writes tells each index of all the sessions, so what an index does with the news is compare a size and a time it holds. A question to the disk or the database for each of them took longer than the row.
- **What can be read again is written now and then.** A count kept of a transcript is held in memory and written with the others every half minute; a launch that finds it short reads on from where the last writing ended.
- **A long list builds only the rows in sight**, with room for the rest above and below, as the opening panel's views do: a row built is its closures, its words shaped and its strings made, at every draw, for rows nobody sees. A list in motion may build whole for the motion's length.
- **A path is a name, not a look at the disk.** `paths::root` starts every path the app names, many times a frame; the move from the old folder name is looked for once a run, not at every call.
- **A picture belongs to the place that shows it.** gpui keeps every picture it decodes from a path or from bytes (`ImageSource::Resource`, `ImageSource::Image`), and its copy on the GPU, for as long as the app runs, and a day of pasted screenshots looked at held 2.4 GB. So each place that shows pictures has a `pictures::Kept` (a conversation's `Detail::pictures`, the composer's, the lightbox's, the file pane's, the comparison's), and a picture is drawn through it (`pictures::through`, or an `image_cache` of it around a markdown view, which catches the pictures it shows). When the place goes, its `Kept` goes, and every picture in it is let go with `drop_image`, its GPU copy too; one made from bytes goes as soon as nothing else holds those bytes (`Kept::sweep`), so a PDF's pages drawn again at a new width leave no copies behind. A thumbnail is decoded no larger than `THUMB_PX` on its longer side, twice the largest box one is drawn in: handed the whole picture, the GPU kept all of it and drew it jagged. `remove_asset` is not a way to let a picture go: it frees the decoded copy and leaves the GPU's.
- **A picture that moves is played a frame at a time.** gpui decodes every frame of a GIF or an animated WebP before it draws one, and keeps on the GPU each frame it has drawn: a GIF of 360 frames of 1600 × 840, 750 KB on disk, held 1.8 GB decoded and as much again on the GPU. Through a `Kept`, a thread of the picture's own decodes its frames in turn, the next two ahead (`pictures::play`); one frame is held and drawn, and the one before goes from the GPU as the next comes in (`pictures::advance`). A GIF's frames are laid on its canvas where each frame covers (`GifFrames`), not built again whole, which the image crate's reader does at every frame, and a thumbnail of a moving picture is kept and worked out again only over what a frame changed (`Small`). The window draws the picture again when a frame's time is up, through the clock's view when the workbench draws it (`pictures::Clock`), so the views it keeps are not drawn with it; it stands still in a window in the background and with less motion asked for, as gpui's own do.
- **An image cache stands over what is inside it in every phase.** gpui's `image_cache` element was over its children's layout and paint and not their prepaint, where a markdown view measures its pictures, so each picture there was read a second time through gpui's own cache, decoded whole and kept until the app quit (`vendor/gpui/UPSTREAM.md`).
- **A layout asked for again is answered from what it was.** gpui's layout asks an element's size several times a frame, and once with no width while it measures what the element would take. The live editor keeps the key of all its layout reads (`Reader::inputs_key`: its reading of the text, the selection, the look, the width, the marks, issues and pieces) and returns at once when that key is unchanged; asked with no width, it answers with its last layout's size, never a layout at a stand-in width. Under an edit, a line's row is kept by a key of what the row is made from, in the line's own bytes, never the whole text's offsets, which shifted every row under a letter typed; and a row, a code block's colors or a table's grid is found by its key where lines came or went above it. A table's row goes by its own words and by the grid it stands on, never by the table's words: keyed by those, a letter in one cell shaped every cell of the table again.
- **Work whose result is thrown away is not done.** A branch that returns early returns before the work only the other branch uses: a LaTeX or Typst file's pieces are its folds, so it is not written as markdown and diffed against its text at every key to be dropped.
- **What runs at every draw compares in place or by a count, never by a copy.** The composer's sync asks its count of readings (`version`) first; the file's spelling sync compares the field's text where it stands.
- **A caret blinks only in the window in front**, as the toolkit's fields do: behind another app's it is not drawn, and it does not draw the window twice a second.
- **A program is started to ask something only where its answer is used.** Whether a CLI runs matters only to a session whose file leaves a turn open, so only such a one asks (`adapters::pi`): asked for every list, it started `pgrep` at every scan of a person whose Pi sessions were all over. What the kernel can say is asked of it and not of a program: a process's parent and name (`peer::parents_of`) come from `proc_pidinfo` on a Mac and `/proc` on Linux.
- **What is read again is what changed.** A session's subagents were read whole at every write to the session, and the search index took a long session's thousands of rows out and put them back once a minute. What goes with something that grows is kept by its size and time, or by where its rows are, and a write touches what differs.
- **A folder is followed, not looked at.** Where the system says what is written in a folder (`watcher::Follow`), nothing is asked of git or the disk while nothing is. What a question itself writes is passed over, or each asks for the next.
- **A thing that grows is built on, and what it was built from is let go.** Built from all its rows at each write, a long session took most of a core while its agent worked, and its rows were most of what the window held. The parts are shared (`Arc`), so what did not change is known by being the same.
- **An item of a list is long too.** Building the rows in sight does nothing for a row that is a hundred screens tall: its parts are drawn as they come into view (`stretch.rs`).
- **A string let go is put in place of, not cleared**: `clear` keeps the room, and the pictures' bytes dropped from a kept session's rows stayed held, hundreds of megabytes of them.
- **One parser reads a markdown file at every key**, the live editor's (pulldown-cmark). The `markdown` crate, which builds a tree, took fifty times as long over the same text.
- **Work leaves the main thread** (reading files, git, ssh, a model's answer), and a clock runs only while it has something to move (`docs/window.md`, Frames).

## A pass

1. Read the log's last entry: the commit it covers to, and what it left.
2. List what is new since (`git log` and `git diff` from that commit): the files, and the parts of the window they draw.
3. Find the hot paths in what is new. What `render` and each row call: a disk read, a system call, a lock, a copy of a list, a parse. Clocks and timers: does anything wake while nothing moves. The main thread: does it wait. Loops off it: how often they poll, and what each turn costs here and on another computer. What grows with use: memory, a list drawn whole, files kept.
4. Time each suspect as it is now.
5. Fix the cause, in the place every caller goes through.
6. Time it again, in the same way.
7. Check that nothing is lost: `cargo test -p emaki-core`, `cargo test -p emaki-app`, and a probe copy of each part changed, in each state it has (`docs/probing.md`).
8. Write the log entry.

## Log

Newest first. Each entry: the version and date, the commit range covered, what was looked at, what was found and done with numbers, and what was left for later.

### v0.8.4, the tokens and the Usage page, 2026-12-29

Covers `7257896..` the commit that adds this one: the tokens' index (`usage.rs`), the Usage page, the figure under the composer and on All Sessions, the openers as handles or buttons, the agents' marks, the readers of a CLI's screen, a subagent told of again, the Antigravity CLI's suggestions. Timed on a made-up home, debug builds, turn about: 5,701 sessions in 300 projects over a year, 700 of them Codex's, and one of 219 MB with 300 subagents. "Before" is the commit the pass began at; where v0.8.4 without tokens (`7257896`) can be timed too, it is beside.

| Counting | Before | After |
|---|---|---|
| First count of all | 9.2 to 9.4 s, 330 MB written | 0.6 s, 29 MB written |
| A look with nothing new | 4.2 ms | 0.3 ms |
| The long session grown by a reply | 17 ms, 20 KB written | 2.1 ms, written once in half a minute |
| One Codex session written to | 25 ms | 0.8 ms |
| A second launch | 248 ms | 30 to 34 ms |
| The sums of everything, all time | 7.6 ms | 2.4 ms |
| The search index's look with nothing new | 12.4 ms | 0.3 ms |

| A draw of the window | `7257896` | Before | After |
|---|---|---|---|
| A session | 13.6 ms | 12.3 to 14.3 ms | 12.5 ms |
| All Sessions | 30.6 ms | 27.8 to 31.9 ms | 18.5 to 20.5 ms |
| Usage, everything | | 74 to 87 ms | 12 to 13 ms |
| Usage, a folder | | 28 to 33 ms | 13.5 ms |

| The long session written to each second, for half a minute | `7257896` | Before | After |
|---|---|---|---|
| Its conversation showing | 15.4% of a core | 13.5%, 876 KB written | 8.1%, 216 KB written |
| Usage showing | | 28.8% | 9.0% |

With nothing going on: 0.95% of a core in `7257896`, 1.00% before, 1.02% after, 6 wakeups a second and no draw in all three, and no process under Emaki. The counting alone holds 256 MB before and 259 after; the whole app's memory was read once a build (407, 316 and 422 MB), too few times to say anything of. The person's own transcripts count to the same tokens and dollars in both builds, session by session.

- **The tokens' index asked the disk about every session at every row.** A look is now at each session's size and time in memory, and only one that differs is gone into (`Usage::sync`). Codex's folders were walked whole for a subagent's rollout; they are listed again when their time changes.
- **Each row an agent wrote was a transaction.** What a session at work says is counted in memory at once and written with the rest every half minute (`settle`); a first count writes 256 files at a time.
- **The search index asked its database about each session** at the same news. It holds which are indexed as they are (`SearchIndex::seen`) and asks again after something else wrote the database.
- **The Usage page looked for each session among all of them at every draw**, and drew every project. What goes by every session is worked out when it changes (`Shown`), a line is priced once, and the projects in sight are built.
- **All Sessions copied every session at every draw**, asked the disk for each project's folder, and built every project. It borrows them, asks memory (`folder_there`), and a project far out of sight is room alone.
- **A tab made its right-click menu at every draw**, which read `config.json` and looked for Claude Code on the disk. It is made at the press.
- `paths::is_temp_dir`, asked of every session at every draw, copies nothing.
- **Settings, Writing started the agent's program each time its window came to the front**, to ask whether it is ready. One found ready is asked again after a minute (`suggest_look_again`); one that is not is asked each time, so a sign-in done elsewhere is seen at once. Read in the code, and not timed.
- **The engine draws a large SVG in pages it gives back, and a picture's edge from its own texels** (`vendor/gpui/UPSTREAM.md`, 37 and 38), from Onyx's pass.
- Seen on the way: a project's count of three figures ran under the sidebar's scroll bar.

Looked at and left: the readers of a CLI's screen, 0.12 ms a look for Codex (0.09 before) and 0.05 for Claude Code, once a second; the figure under the composer, a sum of a session's few lines; the agents' marks, a color each; `build.rs`'s ends of a subagent, kept only as one is told; the Antigravity CLI's process, let go of after three minutes at rest as the others are. The last three were read in the code and not timed, and neither were the openers as buttons beside the handles. The archive's `state.json` is written whole at each copy (1.3 MB on this Mac), which a session at work has once in five minutes.

Left for later: the sidebar builds every project at each draw of its own (300 here, 18 in sight); and what the entries below left.

### v0.8.4, round clips and the settings, 2026-12-28

Covers from the entry below to the commit that adds this one: the settings on `settings-panel`, and the shared engine and file parts. A box cuts what it holds to its curves in the engine now (`vendor/gpui`, `scene_mask.rs`), which asks of everything drawn whether it reaches a round corner. Timed in Sekai, three builds turn about (`sekai/docs/optimize.md`): no frame is longer for it. With the settings open on the page with the panels' picture, 0.03 s of the processor in ten seconds, and no `gpui: waste`.

Left for later: what the entries below left.

### v0.8.4, the account's own limits, 2026-12-28

Covers from the entry below to the commit that adds this one: names written where they stand, the limits asked of the account, the pages and players under the window's own drawing, what fades staying where it is, and the shared crates' new tools. The status line's script, which Claude Code runs at each redraw, takes as long as it did (54 ms before, 55 after, fifteen runs each, turn about). The account is asked only while a Claude session of this computer shows, Emaki is in front and no answer came for five minutes: one short run of Claude Code, 0.6 seconds, no model called. A video or a page under the window's drawing is let go of with its file, as before. The crates and the engine were timed in Sekai (`sekai/docs/optimize.md`): a frame of six kinds of file within 0.03 ms of what it was, the launch the same, nothing taken at rest.

Left for later: what the entries below left.

### v0.8.4, the file pane's foot, 2026-12-27

Covers from the entry below to the commit that adds this one: the foot and the narrow rows of a file in the files panel, which are the shared crates', and the look for computers nearby, which ends with Emaki. The crates were timed in Sekai, whose log has the numbers (`sekai/docs/optimize.md`, the foot and the narrow rows): a document with all of it chosen 7.2 ms a frame to 1.7, a workbook of 150 sheets at this pane's width 1.2 to 0.7, a long text with no empty line checked in 9 seconds of a core where it took minutes. Emaki's own part is which of the card's corners the pane reaches, three flags read at a draw. Looked at and left: the look for computers nearby has a shell beside it that waits on its input and does nothing else.

Left for later: what the entry below left.

### v0.8.3, 2026-12-27

Covers `95fe662..` the commit that adds this entry: gpui 0.3.0 and the toolkit 1.1.0, the notices, the foot's two pills, what is told while away and the Dock's number, a conversation's export, remote files' waiting edits, and the file viewer's tools as the files panel holds them; and the first thing the pass before left, the session showing built whole at each write. The shared file crates were not looked into. Sessions made for it, in a home of their own: 1,515 of them, one of 40,037 rows and 774 rounds (68 MB, thirty subagents), one that is a single turn of 3,370 rows, twelve of 3,000 rows, and a repository with 5,000 changed files. Debug builds, the two in turn, three runs each unless said; a frame is `Window::draw`, an answer coming in is a hundred rows, one every hundred milliseconds, and what the twelve seconds around it took.

| | Before | Now |
|---|---|---|
| A frame of one long turn, all of it asked again | 45 ms, the longest 113 to 123 | 3.3 to 3.6 ms, 3.7 to 4.1 |
| A step of a scroll in it | as a frame: 200 steps were not done in six seconds | 2.3 to 2.6 ms, 7.1 to 7.8 |
| An answer coming into it, the window's thread | 11.7 s, always behind | 1.1 to 1.3 s |
| An answer coming into the long session, all threads | 8.7 to 9.5 s | 1.0 to 1.4 s |
| The session as it is after a write | 200 to 215 ms, and 6 ms of the window's | under 1 ms, and none |
| A frame of the long session, all of it asked again | 5.6 ms | 3.2 to 3.3 ms |
| A step of a scroll in it | 3.3 to 3.5 ms | 2.5 to 2.6 ms |
| A key in the composer, drawn | 1.9 to 2.0 ms | 1.2 ms |
| The first letter, which starts the agent | 30 to 40 ms | 6 to 9 ms |
| Opening the long session | 470 to 500 ms | 240 to 260 ms |
| Opening one of 3,000 rows | 24 to 35 ms | 16 to 19 ms |
| The start, to a session showing (five each) | 1,620 ms (1,554 to 1,682) | 947 ms (882 to 955) |
| The find bar's text of the long session, on the window's thread | 210 ms as it opens and at each write | off it as it opens; 0.2 ms at a write |
| The outline's entries | 24 ms at each write | 6 ms once, 0.8 ms at a write |
| At rest, the long session showing | 1.15% of a core, 895 MB | 0.2%, 272 to 300 MB |
| At rest, eight tabs, an agent behind one saying nothing | 0.8% | 0.2% |
| At rest, the repository's changes showing | 1.0% | 0.3%, no process started, nothing written |
| Ten more sessions opened, and back on the long one | 819 MB, 655 after half a minute | 518 MB, 405 |

Found and fixed:
- `build` went over every row at each write, and `LiveRows` held them: a conversation is built on now (`build/grow.rs`; `docs/conversation.md`). The rounds are shared, so what goes by a round knows one that did not change.
- A round is one item of the list, and all of it was laid out and painted at every frame: only the pieces near the view are now (`stretch.rs`).
- The file is parsed by several threads, sixteen megabytes at a time, and the subagents' files side by side; so are the sessions' two ends at launch, where the archive's copy of each session its agent still has was read too, to be left out.
- The scan listed all the sessions at every write and every four seconds: after a write it reads that one, and at rest it lists them every twenty seconds and tells the window nothing when nothing changed.
- The session showing was looked for some twenty times a draw by writing out every session's key (`is_key`). The hidden terminal's screen was read twice a draw for a model Claude Code's does not name. The sidebar copied every session it groups and asked each for its project.
- What the window remembers, the limits and the names given were written, and waited for, on the window's thread (`later.rs`). The agent's terminal is started ahead on a thread of its own.
- Not a matter of speed: the find bar went to a match's round and stopped at its head, so a match well into a long turn was counted and never seen.

Checked: the 59 sets of rows the core's tests build, and 900 files put together at random from them, build to the same bytes as before; those 59, 400 of the files and the thirteen long sessions grown in steps are the same at each step as read whole. Pictures of the window before and after, at the end, in the middle and back, of the long session and the long turn, are the same to the pixel.

Measured and left as they are: `tell_away` and the Dock's number at each second, not to be seen in a sample; the foot's pills; the search, whose code did not change; git's 90 ms at each write in a repository of 5,000 changes, a process of its own; the shaders compiled at a build's first launch, which the system keeps after. The release binary is 252 MB, where v0.8.3 as it was released is 263.

Left for later:
- A long round is measured whole the first time it is drawn and at a change of width: 100 ms for the turn above, and some 18 ms for a round of forty steps scrolled to. While words are chosen in one, it is drawn whole at each frame, as before.
- From the last pass, still open: a Quarto file's includes read from disk at every key (`quarto::expand`); the live editor reading the whole text at a key; a change of width laying every line out again; `sync_folders` at every draw, 55 µs for 1,515 sessions; a table in a conversation painting all its cells; the opening panel's rows copied at each draw.
- Codex's, Pi's and the Antigravity CLI's sessions are still read whole at each write.
- Not measured: Windows and Linux.

### v0.8.3, 2026-12-24, second pass

Covers `11feb04..` the commit that adds this entry, but for what the pass before it (below) measured: the agents' readers and screens, the scanner, the search index, the session showing as it grows, the files panel's reading of the disk and git, and the file crates taken from the standards, typed in with long files. The work was found by sampling the dev build beside this Mac's own sessions, one of 685 MB being written: a quarter of a core with nobody touching it. Core counts from a throwaway test (release) over a copy of that session, 35,884 rows, and over the person's own index of 970 MB; the window's from a probe copy (debug) with the same session open, a row written to it once a second, and from `sample` while keys went into a markdown file of 241 KB. All taken out when done.

| | Before | This pass |
|---|---|---|
| The window, that session showing, a row written a second | 48.9% of a core, 1814 MB | 18.9%, 1027 MB |
| The session built again at a write | 316 ms | 135 ms |
| The scan's look at it after a write | 28 ms | 3 to 5 ms |
| The session indexed again, its rows written | 0.8 to 2.6 s | 70 ms |
| Read whole | 494 ms | 364 ms |
| The files panel at rest, a repository | some fifteen git processes, 145 ms, every two seconds | none, and one look a minute |
| Which files a new session's CLI has open | 47 ms, `lsof`, on the window's thread too | the kernel asked, no process |
| A key in a long markdown file | 96 ms | 45 ms, of which the pictures' paths 20.6 to 0.4 ms and the headings 20.7 to 0.4 ms |

Found and fixed:
- `LiveRows` read every subagent's file at each write (40% of a build). A row's text was copied before it was parsed, and its keys were hashed to be looked up, which in an object of twenty takes longer than comparing them (a quarter of a build). `one_line` joined the whole of a tool's output to keep its first hundred letters.
- The scan copied every row that says something of background work, twice, and the rows at both ends of the file.
- `docs` has no index by session, so each delete read all of it.
- The files panel asked git by the clock (Rules).
- In the file crates: the pictures' paths and the headings each parsed the file with the slow parser at every key; each spelling mark looked for a carriage return in the whole file; the search for bare links stepped letter by letter; a sheet walked every cell at every draw for how far it goes; a slide's words were laid out twice a draw.

Checked: 231 of this Mac's sessions built to the same bytes by the code before and after; the pictures' paths the same in 1,959 markdown files here, two ways each, and the headings in 5,476, but for four files of another crate's tests with `# #`, which the live editor reads as the new one does; an index grown, changed, cut and written by an older Emaki in between against one made whole.

Tried and not kept: a thread of its own for the English check, for what Harper makes anew a thread. It is 2 ms.

Left for later:
- The session showing is still built from all its rows at each write (135 ms for 35,884 rows, off the window's thread), and its rows held, most of what the window takes with that one open.
- A Quarto file's includes read from disk at every key (`quarto::expand`); the live editor reading the whole text at a key; a change of width laying every line out again; `sync_folders` at every draw; a table in a conversation painting all its cells; the sidebar copying its sessions; the opening panel's rows copied at each draw.
- Not measured: Windows and Linux, where the files panel asks by the clock as before.

### v0.8.3, 2026-12-24

Covers what a window takes at rest and what it takes with many of anything, over the whole app, begun from a commit of 4,920 files that held the history at a full core. Not a pass over everything new since v0.8.2: the file crates taken from the standards were opened with long files and looked at no closer. Frames are gpui's `Window::draw` timed in a probe copy (debug) with the pointer moved; CPU is the process's own time over seven seconds, a session of this Mac at work in the sidebar. The scratch data: a clone of this repository, a repository of 8,000 new files and 2,000 branches, and 1,500 sessions of one project.

| | Before | This pass |
|---|---|---|
| The history on a commit of 4,920 files, a frame | 190 ms | 12 ms |
| The same, nobody touching it | 81% of a core | 7% |
| The list of 2,000 branches, a frame | 56 ms | 12.5 ms |
| The sessions' page with 1,500 of one project open, a frame | 79 ms | 9 ms |
| The tree with a folder of its most open, a frame | 21 ms | 10.6 ms |
| The comparison of 8,000 files, a frame | 16 ms | 12 ms |
| The same window with nothing over it, a frame | 10.5 ms | 10 ms |
| One agent at work, an empty session showing | 13.4% | 6.0 to 6.3% |
| Whole draws a second, nobody touching it | about 30 with an agent at work, 2 for the caret | 0 to 0.4 |
| Discarding 4,000 files | four git processes a file | 2.5 s |

Found and fixed:
- Lists built whole: the history's commits and files (each path measured too), the branches, the structure's heads, the files a pull would write over, a project's sessions, a folder's home, the trash, the tree (Rules, and `docs/window.md`, Frames).
- The clock drew the window whole for a mark that turns; what moves is a `live` now, the composer's caret too. The Mac's window heard every refresh of the display for as long as it was in sight; it rests now (`vendor/gpui/UPSTREAM.md`, 16 and 17).
- A terminal shown was looked at every 33 ms, and one whose program had ended had the window drawn as often; it tells now.
- The question about discarding many compared each file with every changed one at each draw, and a commit and a discard of many did it once; all ask by path. A discard was four processes a file; a commit of some of very many files was past the length a command's arguments may have.
- `ui.json` was written, and waited for, on the main thread at every scan with something new, the same words again; `write_json` writes only what differs. The scan asked the disk three times of each transcript, once now.
- With it, a file all new in the history has the whole width, as in the comparison.
- Every caret there is had the window drawn whole for its blink, and none does now: a Word page's, a slide's, a sheet's cell's, the raw editor's, a field's and the terminal's cursor. At rest with the keyboard in each: 0 to 0.4 whole draws a second, 0.7 to 2% of a core.
- The windows had been hiding two faults by drawing without end, and once at rest they showed: a fade that nobody asked frames for stayed where it stood (a file chosen in the tree, after a click on the empty room), and the settings' window lit by the main window's keys. A fade asks for its own frames now (`docs/window.md`, Frames).

Then every page, panel, list, menu and section of the settings was hovered and pressed as a hand does it, two pictures compared after each (`docs/probing.md`, What a press leaves undrawn), some 250 steps in the default window and a narrow one. A frame took 4 to 19 ms in the middle and 46 at the most, with 4,000 files in the tree and 3,000 changed as with ten. Found besides, and fixed: the tooltips at the head of a file went as they came; every sheet over the window went from one frame to the next; and some twenty tooltips named their keys twice.

Kept from coming back: gpui's debug build says of a list built whole and of a window drawn over and over (`waste.rs`); every page was opened with the data above and no line was left.

Measured and left as they are: the scan, 1.4 to 2.3% of a core with 1,500 sessions, every four seconds; the GPU's part of a step of the clock, which is the 6%.

Left for later:
- The last passes' list, but for the history: the picture paths parsed at every key, a Quarto file's includes read at every key, the rendered editor drawn afresh at every frame, the sidebar copying its sessions, and the rest as v0.8.2 has it.

### v0.8.2, 2026-12-17

Covers `bb8e081..` the commit that adds this entry: the opening panel's three views (the list, columns and icons, its pictures and large icons), the system's file panel in Settings, an open file kept on its place across tabs, the composer's caret at a wrapped line's start, the selected row's icon, the layout's handle by the scroll bar (`shown_scrollbar`, the toolkit's bar saying whether it is drawn), the dropdowns' alignment, red menu items, and Pull All Repos (`pull_all.rs`, `git::behind_remote`, the branch button's dot, a project's Pull). Counts from stopwatches in a probe copy (`docs/probing.md`, debug) over this Mac's own sessions (98) in 16 repositories, the opening panel in a folder of 3,000 files with a folder of 3,000 in it; taken out when done. The same copy checked the list and the columns scrolled 1,250 rows down by the wheel and by their offset, a folder of 3,000 opened in place in the list, and the icons.

| | Before | This pass |
|---|---|---|
| The opening panel's list, a folder of 3,000, a draw | 13 to 23 ms: every row built | 0.5 to 1.2 ms; 1 to 2.5 ms with 3,000 more opened in place |
| Its columns, a draw | 6 ms for one column of 3,000: every row built | 0.5 to 1.7 ms for two of 3,000 |
| The repositories Pull All Repos is for, after each scan (every few seconds while an agent works) | 1.7 to 4.2 ms: each project's name made again for every session, for every project | 0.14 to 1.0 ms, median 0.42 ms: one walk, a name made once a folder |

Found and fixed: the columns built every row of every column at every draw, as the list had since the panel was made (left for later since v0.5.7); both now build what is in sight (Rules). Pull All's list of repositories was worked out again after every scan, the sessions walked once for every project to find its folder.

Measured and left as they are: the icons, 0.6 to 0.8 ms a draw in the same folder, already in sight alone; Pull All's look at the window's tick, 10 µs a second with nothing to ask; a project row's pull mark, 1.5 µs for 16 rows a draw. Read and not measured: the check of a repository (`git ls-remote`, one small request off the main thread, four at a time) at launch, every 15 minutes, back in the window after five and for a folder new to the list; the toolkit's bar saying whether it is drawn, a comparison at each paint and a redraw only when it changes; an open file kept for 15 minutes away, with its place kept after (memory held for that while, by design); the large icons written once a kind and size; the caret's wrap rule, at a key.

Left for later:
- From the last pass, still open: the picture paths of a markdown file parsed at every key (`pictures_from`); a Quarto file's includes read from disk at every key (`quarto::expand`); the rendered editor drawn afresh at every frame, and the structure's heads hashed (`file_heads_now`); a change of width laying every line out again, and `piece_h` keeping a height for every key a piece has had; the file's spelling sync walking the whole text at each draw while it is unchanged; `sync_folders` asking every session whether it is live at every draw of the window; the history building every row of its sheet at each draw; a table in a conversation painting all its cells; a key that widens its column laying that column out in every row, and a file's tables laid out twice as it opens; the composer laid out four times a draw; the sidebar copying every session of its computer into its project's list at each draw; a Claude Code session showing built again from all its rows at each write while its agent works (`LiveRows::build`).
- While a folder opens or shuts in place, the opening panel's list builds its tree whole, 34 ms for 6,000 rows in a debug build, for the motion's few frames; and at rest each view copies its folder's rows (`picker_rows`, `level_rows`) at each draw, most of the 0.5 to 2.5 ms left.

### v0.8.1, 2026-12-15

Covers `627ca5f..` the commit that adds this entry: a monitor past its time no longer keeping a session at work (`model::runs_still`, asked by the sidebar's dot, the toggles and the lists), the input method's candidates by a caret scrolled out of sight (`caret_shift`), a right click on a PDF's word, a session handed over between two Emaki windows (`peer::parents_of`, `Hub::elsewhere_for`), the typed fields' look on a Pi agent's page and the composer's plus in the dark. Counts from a stopwatch in throwaway tests (release), 30 and 200,000 runs after three to warm, taken out when done. A probe copy (`docs/probing.md`) checked the candidates' place with a draft of 160 lines scrolled to its top, a right click on a word, on empty room and inside a selection of a PDF, and the agent page and the composer in both appearances; the handover was seen in this session, moved from the installed Emaki to a build.

| | Before | This pass |
|---|---|---|
| What started a Claude Code not ours, each scan, every ten seconds a process | 1.4 to 1.7 ms: `ps`; 2.5 ms with a second `ps` for the parent's name, as the handover first had it | 0.4 µs: the kernel asked, no process |
| Whether another Emaki has the session, at each draw that asks how a message goes | 154 ns: the registry's record copied | 15 ns: three fields read in place |

Found and fixed: the check for another Emaki added a second program to the one the scanner already started for each Claude Code in a terminal of the person's; both are gone, and the test of it runs a copy of bash named Emaki, since the kernel names a process by its file. The record copied under a lock at every draw to read three fields of it.

Measured and left as they are: nothing else. Read and not measured: `runs_still` parses a time for each thing left running at each draw of a session's row, as the code it replaced did; the candidates' place is worked out at each question of the input method, a few a key; a right click on a PDF walks its page's glyphs once.

Left for later:
- From the last pass, still open: the picture paths of a markdown file parsed at every key (`pictures_from`); a Quarto file's includes read from disk at every key (`quarto::expand`); the rendered editor drawn afresh at every frame, and the structure's heads hashed (`file_heads_now`); a change of width laying every line out again, and `piece_h` keeping a height for every key a piece has had; the file's spelling sync walking the whole text at each draw while it is unchanged; `sync_folders` asking every session whether it is live at every draw of the window; the history building every row of its sheet at each draw; a table in a conversation painting all its cells; a key that widens its column laying that column out in every row, and a file's tables laid out twice as it opens; the composer laid out four times a draw; the opening panel laying out every row of a folder at each draw; the sidebar copying every session of its computer into its project's list at each draw; a Claude Code session showing built again from all its rows at each write while its agent works (`LiveRows::build`).

### v0.8.0, 2026-12-13

Covers `2354acb..` the commit that adds this entry: Pi and the agents built on it (their reader, their CLI, the agents page in lanes, the pages that build one, the guide, the folders looked at by the scanner), Codex updated by itself, shell commands kept for the agents that do not write them, Emaki as a panel in another app, iCloud Drive in Open a Project, words found in Chinese and Japanese, amounts of money told from math, the writing checker in mixed text, the strip on every page and the scroll in an empty sidebar. Counts from a stopwatch in throwaway tests (release), five or seven runs and the median, over 40 made-up Pi sessions of 200 lines, eight agents built here, a folder of 3,000 files and markdown files of 64 to 83 KB; the window's draws from a stopwatch in a probe copy (`docs/probing.md`, debug) with no session and one agent built; all taken out when done. The same probe copy, without it, checked an agent's page while a prompt was put in its folder, a note with amounts and a formula in the rendered editor, and Open a Project in a folder of 60 files.

| | Before | This pass |
|---|---|---|
| Pi's sessions listed, each scan (every few seconds), no turn open | 47 ms, `pgrep` started for each harness with sessions, nearly every scan | 0.3 to 1.1 ms, no process |
| A built agent's page, each draw, what its folder has | 43 µs: four folders and two files read | from memory |
| Pi's page, each draw, whether the skill is there | 2.9 µs: three looks at the disk | from memory |
| The folders of eight agents looked at, each scan | 0.20 ms | 0.47 ms, with what each has, off the window's thread |
| The color of an added agent's mark, a row a draw | 0.74 µs: the list of agents copied | 0.02 µs; its name 0.04 µs |
| Names in Open a Project, 3,000 rows a draw | 1.5 ms: where the home is asked for each, for iCloud Drive | 0.13 to 0.24 ms: asked for a folder of that name alone |
| A key in a markdown file with a formula, 72 KB | 1.4 ms, 0.4 ms of it a second reading to find amounts | 1.1 to 1.2 ms: read once |

Found and fixed: the reader of Pi's sessions asked whether the program runs for every session at every scan, for an answer only a turn left open uses; the pages of the agents built here read the disk at every draw, and showed a part a builder added only when something else drew the window (now the scanner says so); a harness's name and color copied every entry to find one; Open a Project's check for iCloud Drive built the path of the person's home for each row; and a markdown file with two dollars in it was parsed once to look for amounts and again to be read.

Measured and left as they are: the window at rest with the empty sidebar's scroll, on the home page, the agents page, a built agent's page and the guide, at most two draws in five seconds; the guide written from its template at each draw of its page, 6 µs; the English check, 29 ms for 22 KB and 11 ms for 30 KB of Chinese with English in it, off the window's thread, the part that finds the Latin words 0.03 ms of it; every agent's adapter made, 0.03 ms a scan. Read and not measured: a word found with ⌥ or a double click reads its line's letters once; the terminal card reads its screen a second time at a draw to place what is typed; a shell command's output read off the screen only while one runs; a panel beside another app asks for frames only until it is first drawn and stops its clock while it is put away; the agents' releases asked once a day.

Left for later:
- From the last pass, still open: the picture paths of a markdown file parsed at every key (`pictures_from`); a Quarto file's includes read from disk at every key (`quarto::expand`); the rendered editor drawn afresh at every frame, and the structure's heads hashed (`file_heads_now`); a change of width laying every line out again, and `piece_h` keeping a height for every key a piece has had; the file's spelling sync walking the whole text at each draw while it is unchanged; `sync_folders` asking every session whether it is live at every draw of the window; the history building every row of its sheet at each draw; a table in a conversation painting all its cells; a key that widens its column laying that column out in every row, and a file's tables laid out twice as it opens; the composer laid out four times a draw; the opening panel laying out every row of a folder at each draw; the sidebar copying every session of its computer into its project's list at each draw; a Claude Code session showing built again from all its rows at each write while its agent works (`LiveRows::build`).

### v0.7.0, 2026-12-11

Covers `e9281ce..` the commit that adds this entry: the Antigravity CLI (its reader, its CLI on a terminal of ours, its limits from `agy usage`, its mark on a connected computer), Codex and the Antigravity CLI run as their own CLIs with the state read off their screens (`Hub::cli_records`), Claude Code's rewind followed and the two inputs synced at a layout switch, the question card for all three, notices and background work for every agent, the sidebar's live sessions in the order they became live, the Credentials drawer, the agents' update button and the Agents dot, the rendered editor's copy button and link menu, and the grid's heads, held to the cells, with its rubber band. Counts from a stopwatch in a throwaway test (release), over the screens recorded from each CLI while testing the question card and this Mac's own sessions (39 of Claude Code's here, 40 of Codex's, 9 of the Antigravity CLI's; 211 with the archive), each run three times and the settled runs read; from stopwatches in a probe copy (`docs/probing.md`, debug) over the same sessions, with a CSV of 121 rows by 30 columns in the file pane; all taken out when done. The probe copy checked the grid stretched while held, let go on time and came back, then stretched again.

| | Before | This pass |
|---|---|---|
| Codex's sessions listed, each scan (every few seconds) | 7.1 ms for 40: every rollout and its subagents' read whole and built | 0.33 ms: kept by path until the rollout, a subagent's rollout or the session's name changes |
| The Antigravity CLI's, each scan | 0.96 ms for 9: every transcript read whole and built | 0.08 ms: kept until the transcript, its summary or whether a CLI runs changes |
| Every agent's sessions with the archive, each scan | 12.4 ms for 211 | 4.5 ms |
| A grid held past its edge by fingers, up to 1.5 s | a frame asked for at every frame, nothing moving: 38 in one hold in a window behind, 180 at 120 Hz | none: one timer at the hold's end; the window's draws in the hold were the clock's for a live session's mark, every 67 ms |

Found and fixed: Codex's reader said its peek was kept on the file's size and time, as Claude Code's is, and it was not; the Antigravity CLI's was made the same way; both read every transcript on the machine whole at every scan, which grows with how much the agent is used (Rules, a lookup answered from memory). The grid's rubber band asked for frames while it stood still in a hold (`docs/window.md`, Frames: a clock runs only while it has something to move).

Measured and left as they are: reading a CLI's state off its screen (`working`, `dialog`, `trust`, `held` and `prompt` in turn, as `cli_records` does at each look of the registry), 22 to 44 µs a screen of Codex's and 34 µs of the Antigravity CLI's, the most of it the check for a panel over the input; the notes, the warning and the model off a screen, 0.5 to 10 µs each; a new session's id looked for in the agent's folders until it names one (`cli::found_session`), 71 µs for Codex and 33 µs for the Antigravity CLI; the sidebar's live sessions put first in each project, 23 µs a draw in a debug build. Read and not measured: `agy usage` at most every five minutes while an Antigravity session shows; `agy models` once a probe of a connected computer, at Settings' asking; the agents' releases asked once a day; the inputs synced only at a layout switch; the copy button's block found at a move of the pointer over the file, a walk of its code blocks; the Credentials drawer and the Agents dot moving on the clock only while they change.

Left for later:
- From the last pass, still open: the picture paths of a markdown file parsed at every key (`pictures_from`); a Quarto file's includes read from disk at every key (`quarto::expand`); the rendered editor drawn afresh at every frame, and the structure's heads hashed (`file_heads_now`); a change of width laying every line out again, and `piece_h` keeping a height for every key a piece has had; the file's spelling sync walking the whole text at each draw while it is unchanged; `sync_folders` asking every session whether it is live at every draw of the window; the history building every row of its sheet at each draw; a table in a conversation painting all its cells; a key that widens its column laying that column out in every row, and a file's tables laid out twice as it opens; the composer laid out four times a draw; the opening panel laying out every row of a folder at each draw; the sidebar copying every session of its computer into its project's list at each draw; a Claude Code session showing built again from all its rows at each write while its agent works (`LiveRows::build`).

### Motions with no id, 2026-12-10

Covers `d399ac9` (v0.6.2) to the commit that adds this entry: every motion over something with an id moved off `with_animation` onto our own clock (`Workbench::amount`, `progress`, `run`, `born_at`, `next_frame`): the conversation's folds and cards, the tray's lines and toggles, the sidebar's new rows, folders, sections, the trash and the Hidden button, a project folding, the sessions page's folders, sections and manage bar, the tabs' widths and a new pill, the menus, the terminal and dialog cards, the unread pill, a tab's first read, the files, terminal, file and PDF panels, the find card, the structure list, a new tree row, the changes view's going, the opening panel's menus, places and rows, the settings' language fade, buttons and saved computers, the lightbox's steps, the Explain button, the branch strip, and the code editor's find panel. What was looked at: what asks for frames now. `next_frame` asks only while it is drawn, and it is drawn only while a value from a clock runs: in probe copies each motion asked in one burst no longer than the motion (a fold 12 frames over 207 ms, a tab's width and a tab's first read 28 over 215 ms, a menu 9 over 131 ms), then none until the next. The find panel asks only while it closes or its replace row turns, bounded by `SEARCH_ANIM`. A menu's going asks for its frames now; before, nothing did between its start and the timer at its end. At rest a box left out or drawn plain does less than the animation element it replaced, which looked up its state every frame, and a tab no longer starts an animation at every change of a width. Nothing found to change, nothing left for later.

### v0.6.2, 2026-12-09

Covers `8bd67db..` the commit that adds this entry: the data folder moved to `~/.alkaline/emaki` (`paths::root` found once a run, the move held while another Emaki runs, the folders from before left out of the home page and the index, paths written under them pointed at the new place), the status line writing beside its own folder, a session whose file moved read again by the search index, the Updates row's notes cut to fit, and the daily check saying when GitHub cannot be reached; `ae5db84` (v0.6.1) changes no code. Counts from a stopwatch in a throwaway test (release) over 2,045 made-up sessions, built at the last entry's commit, at `946ffd6` and with this pass, run in turn five times and the median taken; `paths::root`'s first call timed in a fresh process seven times; the status line's script run 41 times a version in turn, and its one line 200 times in a loop, nine times, the medians; the Updates note's frames from a stopwatch in a probe copy (`docs/probing.md`), all taken out when done. Five other passes were building on this computer at the same time (a load of 30 to 57 on 14 cores), so the times are slow and the ratios are what to read. A probe copy over five scratch projects in `/Users/Shared` checked the home page's projects and, before and after the note's fade, the Updates row; `emaki-core sync` over the same sessions read none again with nothing changed and one again when its file moved; the status line's script wrote the same files and line from a full path, a relative one and a bare name.

| | Before | This pass |
|---|---|---|
| `paths::root`'s first call with no data folder and none to move (a first launch, or a run of the CLI before one) | 29 ms: `pgrep` for another Emaki | 12 µs: `pgrep` only when there is a folder to move |
| Whether a folder is in a data folder from before, 2,045 sessions (the home page and the opening panel's Recent at each draw, until four folders are found; the index, an archived session each, at each scan) | 470 µs: `Path::starts_with` on two folders; 3.7 µs in v0.6.1 with one folder and a string | 9.4 µs: two strings, cut at a separator |
| The search index's check of every session at each sync, 2,045 sessions (every few seconds while an agent works) | 4.5 ms: the statement prepared again each session and the path copied out; 4.0 ms in v0.6.1 without the path | 2.5 ms: the statement kept and the path compared in place |
| The status line's script finding its data folder, at every refresh of every session's line | 3.2 ms: `dirname` and two subshells; 0.04 ms in v0.6.1 | 0.07 ms: from `$0`, no process; the whole script 112 to 121 ms either way under this load |
| The Updates note's fade out | timed from its first drawing: a 6 s timer woke 17 ms late and left 380 ms of the fade in 24 frames, and the 6.4 s one woke 433 ms late; as late a first timer leaves no fade at all, as mado's pass saw | 25 frames, its whole 400 ms, timed from the frame that starts it (`passing`, `Said`) |

Found and fixed: the move asked `pgrep` whenever the new folder was missing, before looking for an old folder to move, as kotoba's and tabflip's passes found too; the check for the folders from before, made correct by component (`~/.emaki-removed` is not in `~/.emaki`), took each path apart and asked it of two folders, at each draw of the home page (`paths::is_within` keeps the correctness as a string); the search index's new path comparison copied the path out of each row and prepared its statement anew for every session at each sync; the status line found its folder by starting two processes at every refresh; and the Updates note's fade out was cut by a late timer, as mado's pass found (`docs/design.md`, A press moves nothing).

Measured and left as they are: `paths::root` after its first call, 46 ns (104 ns in v0.6.1, which built the name at each call), most of it the read of `EMAKI_HOME`; its first call with a folder to move and another Emaki running, 26 ms for `pgrep`, once a run and only until the move is made; `legacy_roots`, 0.18 µs, built once a draw of the home page and the panel, once a scan, at each attached file's path read from a transcript (beside a look at its size on disk) and at launch for the status line's setting. Read and not measured: the Updates note's timers, one when it is first drawn and one as it starts to fade, one-shot, and only while Settings shows About; a download's progress stands with none; the daily check sets its time before it asks, so one that fails waits a day; Connection failed and the connect note are one animation over their whole time, drawn at the display's rate, with a timer that only clears what is no longer seen, so a late one cuts nothing; a remote's sessions checked for Emaki's own folders by two substring searches each at a scan.

Left for later:
- From the last pass, still open: the picture paths of a markdown file parsed at every key (`pictures_from`); a Quarto file's includes read from disk at every key (`quarto::expand`); the rendered editor drawn afresh at every frame, and the structure's heads hashed (`file_heads_now`); a change of width laying every line out again, and `piece_h` keeping a height for every key a piece has had; the file's spelling sync walking the whole text at each draw while it is unchanged; `sync_folders` asking every session whether it is live at every draw of the window; the history building every row of its sheet at each draw; a table in a conversation painting all its cells; a key that widens its column laying that column out in every row, and a file's tables laid out twice as it opens; the composer laid out four times a draw; the opening panel laying out every row of a folder at each draw; the sidebar copying every session of its computer into its project's list at each draw; a Claude Code session showing built again from all its rows at each write while its agent works (`LiveRows::build`).

### v0.6.1, 2026-12-05

Covers `2f10eec..` the commit that adds this entry: a connected computer asleep, out of reach and woken (the knock, the local network's names, its power and lid in the watch), the home page's computer tabs, a `!` command's output while it runs, the Updates row's notes and the sign-in strip over a computer's ways, and a stopped message kept in step with the terminal (the window's check, and the transcript's rule for a prompt taken back with no marker). Counts from `time` on the remote's script here, twenty runs, the second of two; from a stopwatch in a throwaway test (release) over this session's own transcript of 23,095 rows; and from the running dev build's processes. The home page, the Updates row and the sign-in strip were checked in a probe copy (`docs/probing.md`) as they were made; the power script and a link's rest by their tests.

| | Before | This pass |
|---|---|---|
| The watch on a connected Mac, its power each second, plugged in | 18 ms of CPU: `pmset`, `head` and a search of the IO registry for the lid | 4.8 ms: `pmset` alone, the lid asked only on its battery |
| The same on its battery | 18 ms | 13 ms: no `head` |
| A link resting (a computer asleep, between knocks) | awake four times a second; a poke seen up to 250 ms late | once a second, for this Mac's own sleep; a poke at once |
| The prompts taken back, a transcript of 23,095 rows, at each read of the conversation | 7.9 ms, 14 rows found | 5.9 ms, 19: each prompt's rows walked only until the agent's first |

Found and fixed: the power check added to the watch ran three programs a second on the remote for as long as it was linked, the most of it for a lid that only matters on a battery; and a link waited by looking four times a second, which a computer asleep most of the day now does all day (Rules, nothing woken for what is not used).

Measured and left as they are: the local network's browser, one `dns-sd` for the app, 0.04 s of CPU in nearly three hours and 1.4 MB; a knock every five seconds while a computer sleeps, a connection tried and its address kept ten minutes; during a Mac's dark wake, one short ssh a knock for a minute at the most, which is what says its lid opened; a long session read whole at each write while its agent works, 55 ms for 23,095 rows, off the window's thread. Read and not measured: the window's stop check, which returns at once unless a stop or a message sent from here is waiting, and reads the terminal's screen only then; the home page's tabs and the sidebar's Asleep line, from memory; a `!` command's screen read only while one runs.

Left for later:
- From the last pass, still open: the picture paths of a markdown file parsed at every key (`pictures_from`); a Quarto file's includes read from disk at every key (`quarto::expand`); the rendered editor drawn afresh at every frame, and the structure's heads hashed (`file_heads_now`); a change of width laying every line out again, and `piece_h` keeping a height for every key a piece has had; the file's spelling sync walking the whole text at each draw while it is unchanged; `sync_folders` asking every session whether it is live at every draw of the window; the history building every row of its sheet at each draw; a table in a conversation painting all its cells; a key that widens its column laying that column out in every row, and a file's tables laid out twice as it opens; the composer laid out four times a draw; the opening panel laying out every row of a folder at each draw; the sidebar copying every session of its computer into its project's list at each draw.
- A Claude Code session showing is built again from all its rows at each write while its agent works (`LiveRows::build`), 55 ms for 23,095: building on from the last round, as its rows are read on, would be the new rows' cost.

### v0.6.0, 2026-12-04

Covers `dac887f..` the commit that adds this entry: a saved computer's kept keys forgotten when it is removed, and a key that changed shown on its way with Trust New Key; besides, the release scripts for a release made from a remote computer, which the app does not run. Counts from a stopwatch in a throwaway test (release) and from `time` on the real calls, the second of two runs, taken out when done; a probe copy here (`docs/probing.md`) with a saved computer at this Mac's own address and a wrong key kept for it checked Key changed, Trust New Key and the key taken after.

| | Before | This pass |
|---|---|---|
| A way's row, each draw of Connected Devices | nothing asked | whether its computer's key changed, 1.9 ns |
| A computer removed, or a new key trusted | nothing done | its keys forgotten off the window's thread, about 10 ms (`ssh -G` and `ssh-keygen -R`) |
| A computer whose key changed | tried again for as long as it stayed connected: nine times in its first ten minutes and every two minutes after, an ssh process each, by the link's own waits | tried once, then disconnected until the key is trusted |

Found and fixed: nothing. The change takes work away: a link that cannot succeed no longer goes on trying.

Left for later:
- From the last pass, still open: the picture paths of a markdown file parsed at every key (`pictures_from`); a Quarto file's includes read from disk at every key (`quarto::expand`); the rendered editor drawn afresh at every frame, and the structure's heads hashed (`file_heads_now`); a change of width laying every line out again, and `piece_h` keeping a height for every key a piece has had; the file's spelling sync walking the whole text at each draw while it is unchanged; `sync_folders` asking every session whether it is live at every draw of the window; the history building every row of its sheet at each draw; a table in a conversation painting all its cells; a key that widens its column laying that column out in every row, and a file's tables laid out twice as it opens; the composer laid out four times a draw; the opening panel laying out every row of a folder at each draw; the sidebar copying every session of its computer into its project's list at each draw.

### v0.5.7, 2026-12-04

Covers `56ab5b0..` the commit that adds this entry: the opening panel (Open a Project, Attach, the picture), the home page redone around its computer, the computer switcher, Pinned and Recent, what the system hides left out of both panels, the sidebar's order, Old projects, remote temporary sessions, a remote's builds and GitHub's sign-in there, git's stash, and "@" on a remote session. The dev build, a probe copy (`docs/probing.md`) on the person's computer of 2,045 sessions in about 60 projects, with a folder of 3,000 files and the home folder for the panel; counts from stopwatches in the copy, the settled draws of one run, taken out when done; the "@" check timed in a throwaway test over a list of 30,000 paths. The same probe copy checked the home page's projects, two rows chosen and joined in the panel with Open held, and Name's width in the folder of 3,000.

| | Before | This pass |
|---|---|---|
| The opening panel drawn, a folder of 3,000 files | 19 to 25 ms a frame, the rows built three times and each row's place found by a walk of all of them | 12.6 to 13.9 ms, the rows built once |
| Its first draw there, Name's width | 97 ms: every name shaped | 18 ms: the 64 longest |
| The home page's projects, each draw | 26 µs: a look at the disk for each folder | 7.7 µs: from memory |
| Whether a remote session's "@" names a file, a list of 30,000 | 48 µs, a walk of the list | 0.04 µs, a set |

Found and fixed: each of the panel's rows found its place among all the rows to say whether the rows beside it were chosen, for every row at every draw; the rows were built again to key Name's width and to say whether Open can be pressed; every name of a folder was shaped for Name's width at its first draw; the home page and the panel's Recent asked the disk whether each folder is there at every draw; and the "@" check added for a remote session walked that computer's whole list for each "@" of each prompt at every draw (Rules).

Measured and left as they are: the panel in the home folder, 0.35 to 0.9 ms a frame; the home page, 0.13 ms; the sidebar, 2.4 ms a draw with these sessions, 0.12 ms of it for its temporary and old projects and 0.18 ms for its archived rows. Not measured: the one more look at each entry the panel's listing asks for the system's hidden mark, off the window's thread.

Left for later:
- From the last pass, still open: the picture paths of a markdown file parsed at every key (`pictures_from`); a Quarto file's includes read from disk at every key (`quarto::expand`); the rendered editor drawn afresh at every frame, and the structure's heads hashed (`file_heads_now`); a change of width laying every line out again, and `piece_h` keeping a height for every key a piece has had; the file's spelling sync walking the whole text at each draw while it is unchanged; `sync_folders` asking every session whether it is live at every draw of the window; the history building every row of its sheet at each draw; a table in a conversation painting all its cells; a key that widens its column laying that column out in every row, and a file's tables laid out twice as it opens; the composer laid out four times a draw.
- The opening panel lays out every row of the folder at each draw, 13 ms for 3,000: drawing those in sight, with room for the rest, as a `uniform_list` does, keeping the rows that grow in and shrink away and the folders opened in place.
- The sidebar copies every session of its computer into its project's list at each draw, 1.3 to 1.5 ms of its 2.4 ms for 2,045 sessions: a project's name built and the session copied for each. Kept by the index's version and the computer, or lists of references, it would be nothing between changes. A table by name in place of the walk of the projects made no difference and was not kept.

### v0.5.6, 2026-11-23

Covers `b4b4c1b..` the commit that adds this entry: the sidebar's top line and columns, a table's cells as units of the selection, the rendered editor's wide tables, the history's file names, the files panel's fit, the source editor's margin, and the fades at the panels' edges. The dev build, a probe copy (`docs/probing.md`) on a scratch project in `/private/tmp`: a markdown file with a table of 61 rows by 6 columns (words, bold, code among words, links), one of 41 rows by 30 columns, a conversation whose reply is a table of 41 rows by 6, and a commit of 345 files. Counts from stopwatches in the copy, taken out when done. The table's layout was then run with the changes switched off and on over the same steps (keys typed in a cell, undone, a column's edge dragged, a cell's words deleted, the table scrolled sideways), and the pictures compared: the same pixel for pixel but for the caret and what the pointer lights.

| | Before | This pass |
|---|---|---|
| A key in a cell, a table of 61 rows by 6 columns | 4.9 to 7.6 ms: every cell measured again (6.4 ms) and every row laid out again | 0.4 to 0.8 ms: its own row |
| A key in a cell, a table of 41 rows by 30 columns | 19 to 24 ms | 0.5 to 2.3 ms, the most where the key widens its column |
| That table painted, a frame, 4 of its 30 columns in sight | 284 µs: all 30 columns | 160 µs: those in sight |

Found and fixed: a table's grid was keyed by all its words and each row by its grid's key, so a letter in one cell measured every cell of the table and laid every row out again, each a shaping of its words by the system. Now what a row's cells ask is kept by the row's key, a grid whose columns come out as they were stands with the rows on it, and a row on a new grid keeps the cells whose column is as wide as it was (Rules; `docs/composer.md`). A width change measures nothing again.

Measured and left as they are: an edge's fade, 0.4 µs a frame each, ten in the window at the most; the marks around a table's cells in a conversation, 10 µs for 246 cells in a table whose paint is 0.5 to 1 ms; the history's file rows, 0.98 ms for 345 files at a draw of the sheet, 59 µs of it the measure that says whether a path is cut. Read and not measured: the sidebar's top line, whose rows changed their air and nothing they compute. Added after the measuring and not measured: the line and corners drawn over a table's frame in a conversation, one canvas a table, and the rail's pair.

Left for later:
- From the last pass, still open: the picture paths of a markdown file parsed at every key (`pictures_from`); a Quarto file's includes read from disk at every key (`quarto::expand`); the rendered editor drawn afresh at every frame, and the structure's heads hashed (`file_heads_now`); a change of width laying every line out again, and `piece_h` keeping a height for every key a piece has had; the file's spelling sync walking the whole text at each draw while it is unchanged; `sync_folders` asking every session whether it is live at every draw of the window.
- The history builds a row for every file of a commit and every commit at each draw of its sheet, a millisecond for 345 files: a `uniform_list`, as the comparison's files are, builds those in sight.
- A table in a conversation paints all its cells whatever part of it is in sight, 0.5 to 1 ms for 41 rows.
- A key that widens its column still lays out that column's cell in every row, and a file opened lays its tables out twice, at two widths.
- The composer's layout is done four times at each draw of the workbench, a few microseconds each with a line in it: what it reads changes between the asks of one frame, so the last layout is not the one asked for again.

### v0.5.5, 2026-11-21

Covers `v0.5.4..` the commit that adds this entry: the editor's crash fixes and the v0.5.4 reports, a click on a rendered block landing on the letter clicked, and the sidebar reworked (one list of projects, the line of what is put away, Collapse All Projects, open folders kept past a launch, tooltips in kept views). The last entry's range ends at `a068b41`; `81a4bc9` (v0.5.4) and the README's pictures after it change no code. A debug build, a probe copy (`docs/probing.md`) of 2,040 sessions in 60 projects, four open and two pinned; counts from a stopwatch in the copy or a throwaway test, the settled draws of one run, taken out when done. The same probe copy and a scratch project in `/private/tmp` checked the Collapse All button with folders open and shut, and a click on a rendered block landing on its letter.

| | Before | This pass |
|---|---|---|
| The sidebar drawn, 2,040 sessions | 5.0 ms, of it 1.4 ms for whether Collapse All has anything to fold: a set of every session's project, a string each | 3.55 ms: the computer's own rows asked whether one is open |
| Inline code's font features, a code span a layout | made anew, 80 to 105 ns | shared, 5 ns |
| Where a rendered block's words were painted, each frame | the list given up and grown again | its room kept from frame to frame |

Measured and left as they are: the folders a live session opens (`sync_folders`), 70 to 120 µs a draw of the window with these sessions, none live; the pin moves, a list of the projects' names and their heights kept at each draw of the sidebar, a few dozen short strings; the editor's way from a click to its letter, which runs at the click alone. Not measured: the hitbox each tooltip's trigger lays (UPSTREAM 84), one a trigger a frame, a few dozen in the window.

Left for later:
- From the last pass, still open: the picture paths of a markdown file parsed at every key (`pictures_from`); a Quarto file's includes read from disk at every key (`quarto::expand`); the rendered editor drawn afresh at every frame, and the structure's heads hashed (`file_heads_now`); a change of width laying every line out again, and `piece_h` keeping a height for every key a piece has had; the file's spelling sync walking the whole text at each draw while it is unchanged.
- `sync_folders` asks every session whether it is live at every draw of the window: answered from the hub's word when a session's state changes, it would be nothing between.

### v0.5.4, 2026-11-13

Covers `c781dcb..` the commit that adds this entry: links and carets in the live editor, the folders held at the top of the tree, blank lines, and LaTeX and Typst read lightly in the rendered editor with their code folded. Counts from a stopwatch in a throwaway test (debug), the second of two runs, on a Typst file of 900 lines and a text of 240 KB, taken out when done; a probe copy on a scratch project in `/private/tmp` (`docs/probing.md`) checked a `.typ` file typed in, a markdown file's spelling marks and blank lines, and the composer's marks for text set from outside.

| | Before | This pass |
|---|---|---|
| A key in a `.typ` file of 900 lines, the pane's pieces | 9.2 ms: written as markdown (5.2 ms) and diffed against the text (4.0 ms), then dropped, and the folds (0.2 ms) | the folds, 0.2 ms |
| A markdown file with no raw block of Typst or LaTeX, a key | the whole text copied and walked for folds | nothing |
| The file's spelling sync, each draw, 240 KB open | two copies of the text, 33 µs | one walk in place, 15 µs |
| The composer's spelling sync, each draw | its text joined and copied | a count compared |
| Blank lines' heights, a run of k | k² looks | k |

Measured and left as they are: the folders held at the top of the tree walk the rows at most five times a draw of the files panel; the reading of a LaTeX or Typst file at a key, 0.25 ms for 900 lines, and of markdown, 0.7 ms.

Left for later:
- From the last pass, still open: the picture paths of a markdown file parsed at every key (`pictures_from`); a Quarto file's includes read from disk at every key (`quarto::expand`); the rendered editor drawn afresh at every frame, and the structure's heads hashed (`file_heads_now`); a change of width laying every line out again, and `piece_h` keeping a height for every key a piece has had.
- The file's spelling sync still walks the whole text at each draw while it is unchanged: a count of changes from the field would make it one comparison.

### v0.5.3, 2026-11-12

Covers `8196125..` the commit that adds this entry: the live composer, the rendered editor, custom fonts with their styles, and the smaller cut for code among words. A debug build, a probe copy on a scratch project in `/private/tmp` (`docs/probing.md`), a session open and a markdown file of 240 KB (837 lines, one picture and two `<img>` tags) in the rendered editor, the window behind the terminal; counts from a stopwatch taken out when done. The live editor's and the rendered editor's parts were read for this pass by two reviewers, whose list the checks below went by.

| | Before | This pass |
|---|---|---|
| Window drawn, a session open, nothing moving | about 20 a second | one in five seconds |
| The file's layout, each draw | asked 16 times; three of them the whole file again (5 to 9 ms each) | asked 16 times, each a check of one key (0.1 ms) |
| The file's layout, a letter typed at its top, or a line added | about 1 ms a call, 16 calls a frame | 0.35 to 3 ms, once |
| The smaller monospace cuts, at launch | 21 faces, 8.7 ms, 4.2 MB kept (release) | the family in use, 1.4 ms |

Found and fixed:
- The toggles under the composer asked the window's clock for its phase at every draw, for a dot drawn only while something runs; so did the outline's summary. Every open session kept the clock going (`docs/window.md`, Frames). This predates the range.
- gpui's layout measured the live editor with no width, and the editor laid the whole text out at 600 points and again at its own width, three times a frame. Now that question is answered from the last layout, and a layout whose reads are unchanged is not done (Rules).
- A line's key hashed its spans, marks and issues by the whole text's offsets, so a letter typed made every line under it new: 1,577 of 4,052 lines in a reviewer's count. Keys are by the line's bytes; when lines come or go, rows, code colors and table grids are found by key. Whether the selection touches a span summed every line before it, at every span of every line; it is one addition now.
- The caret's blink drew the window twice a second behind another app's, and the workbench redrew whenever the composer did, throwing the conversation's list and the sidebar out of their kept views at each blink. The blink stops in the background; the composer redraws by itself.
- The rendered editor copied the whole file at every frame to see whether it had changed; it compares in place now. Each key counted the lines before each block from the file's start (quadratic in the blocks), found each block's place by a walk through the runs, and kept its blocks' keys in a list; it counts on, halves, and keeps a set. The picture paths are read through the markdown parser only in a file that has a picture or an `<img>`.
- The inline cuts were made for all 21 monospace faces at launch, on the main thread; now for the family `look::install` sets, once.

Measured and left as they are: the custom font list built again at each frame of its slide (29 µs for 285 families), and the system's families read again (125 ms off the main thread) only when the list opens after the settings window comes back to the front.

Left for later:
- A key in the rendered editor still costs 14 to 22 ms (debug) in a file with a picture: `pictures_from` parses the whole file with the `markdown` crate. Move it off the main thread, or to pulldown-cmark's offsets with a test that the edits are the same.
- A Quarto file reads its includes, `_quarto.yml`, `_variables.yml` and its bibliography from disk at every key (`quarto::expand`): keep them by path, looked at again on the watcher's word.
- The rendered editor is drawn afresh at every frame, not as a kept view as the reading view was, and the hidden raw editor's text is copied at each frame to sync its marks (`file_writing_sync`), as the structure's heads are hashed (`file_heads_now`).
- A change of width lays out every line again (a pane opening, a resize), and `piece_h` keeps a height for every key a piece has had.

### v0.5.3, 2026-11-10

Covers `v0.5.2..` the commit that adds this entry: what memory a moving picture takes, from a memory report written at 6.3 GB, two days into a run, with two tabs open: one picture in the file's pane held 1845 MB, and the GPU 1.8 GB. The picture was mado's `.github/readme.gif`, 360 frames of 1600 × 840 in 750 KB; 360 × 1600 × 840 × 4 bytes is the 1845 MB to the megabyte.

Found and fixed: gpui decoded every frame of a GIF before drawing one and kept each frame it drew on the GPU; now a picture that moves is played a frame at a time, and a thumbnail of one is worked out again only where a frame changed it (Rules). Found with it: a markdown view's pictures were read a second time through gpui's cache and kept until the app quit, since the image cache was not over its children's prepaint; and a GIF in the file's pane did not move unless something else drew the window, while gpui asked for every frame the display has to move it.

Release builds, a probe copy of each with its own bundle identifier on a scratch project in `/private/tmp` holding the GIF and mado's README (`docs/probing.md`), the window in front; CPU is the share of a core over 20 seconds, from the CPU time the process used:

| | v0.5.2 | This pass |
|---|---|---|
| Nothing open | 252 MB, 13.7% | 254 MB, 13.3% |
| The GIF in the file's pane | 2455 MB, 13.8%, the picture standing still | 305 MB, 28.2%, playing |
| mado's README, which shows it | 6264 MB, 2.3 GB of it on the GPU, 30.4%, playing | 315 MB, 23 MB on the GPU, 30.2%, playing |
| The GIF in the composer's chip | 882 MB | 284 MB, 22.5%, playing |
| Any of them, the window in the background | 10 to 12% | 10 to 12%: the picture stops |

The chip brought down whole at every frame, as the first version of this pass did, took 33.5% in the same build: the thumbnail's work went from about 20 points to about 9 over the copy with nothing open, and 6.7 ms a frame to 0.12 ms (`cargo test`), since this GIF's frames change 5.6% of it on average; the thumbnails are the same to the byte. The 360 frames decoded once took 794 ms with the image crate's reader and 202 ms with `GifFrames`, the same to the byte. What is left while one plays is the window drawn at each of its 30 frames a second, as a window is while an agent's mark turns, and for one at its own size the frame put on the GPU.

Left for later: nothing.

### v0.5.2, 2026-11-08

Covers `v0.5.1..` the commit that adds this entry: what memory a picture takes, from a memory report written at 3 GB after 23 hours with four tabs open: 1.3 GB of the heap in about 126 blocks of ten megabytes, and 1.1 GB on the GPU. The window's own counts were small; the pictures were in gpui's caches, which they do not see.

Found and fixed: every picture the window drew was decoded whole and kept by gpui, on the heap and on the GPU, until the app quit: a conversation's thumbnails, the composer's chips, the lightbox's pictures, the file pane's pictures, PDF pages and HTML strips, the comparison's pictures and a markdown file's. Closing the tab let none of them go. Now each place's pictures go with it (Rules, a picture belongs to the place that shows it), a thumbnail is decoded at 640 pixels at most, and two pictures are decoded at a time (`pictures::DECODING`): twenty decoded together left some 400 MB of scratch the allocator gave back only over a minute or more (`vmmap`, Malloc Large (empty)). A probe copy (`docs/probing.md`), a session of one prompt with twenty pasted pictures of 2000 × 1288, measured with `footprint`:

| | Before | After |
|---|---|---|
| A session without pictures open | 257 MB | 258 MB |
| The twenty-picture session opened | 831 MB | 367 MB, 303 MB a minute later |
| Its tab closed | 737 MB | 268 MB |
| The lightbox opened on the twenty, then closed | not measured | +225 MB while open, 218 MB of it back on closing |

What the open session holds is the twenty thumbnails, twenty blocks of about a megabyte (`heap`), and as much again on the GPU.

Left for later: nothing.

### Before the log

Passes before this log were not written down by what they covered. Together they cover the app as it stood at `v0.4.3`, the first logged pass's start:

- v0.4.1: reading files, git and spell checking left the main thread.
- v0.3.2: a fraction of the CPU and power while an agent works (the window's clock, kept views: `docs/window.md`, Frames); a long session or a large file no longer slows the window.
- v0.2.6: long sessions open about four times faster.
