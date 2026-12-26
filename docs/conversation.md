# Drawing a conversation

About `crates/emaki-app/src/transcript.rs`, the conversation list in `crates/emaki-app/src/workbench.rs`, and `crates/emaki-core/src/find.rs`.

## Rules

- **A measure closure sees the root's text style.** What `request_measured_layout` is handed runs when the window lays the whole tree out, with the root's style on the stack, not the element's: take `window.text_style()` and `window.line_height()` in `request_layout` and move them in. The vendored inline flow (a paragraph with a picture among its words) measured its lines in the root's sans and painted them in the conversation's serif, and every line's last words wrapped onto a line of their own, over the next (UPSTREAM.md 50).
- Never splice a list item the reader may be inside. gpui's `ListState` moves the scroll anchor to the start of any spliced range that contains it, and a live session's last round is one tall item, so a re-splice on reload throws the reader to the top of that round.
- `set_detail` tells the list only about a change in count (append new rounds, reset on a rewrite). Toggling a tool, thought, run or thumbnail just notifies: items render from the current session whenever the list is drawn afresh and are re-measured as they render.
- The list is a view the window keeps between frames (`transcript::ConversationList`; `docs/window.md`, Frames). It observes the workbench and is drawn afresh at each of its notifies, and a frame that changes nothing in it (a step of the clock, the terminal panel's screen) replays its last drawing: a change it shows reaches it through a notify of the workbench or of something drawn in it, never through a field read at the next frame alone. Its text views are kept in the window's selection (`KeptViews`, through `ambient::Within` while a row is made).
- The kept view draws the list it was last handed until it is handed another, told apart by which list it is (`Detail::born`), never by the session's key. A session's tab closed and opened again gets a new list under the same key: kept by the key, the view drew the old one for the rest of the run, with the rounds it had then and none of the cards under it, while every new round went to a list nobody drew.
- The session showing keeps its rows between reads (`build::LiveRows`): a change reads the new rows only and builds the model from the kept ones, as a whole read builds it. Read whole at each write, a session of 249 MB took half a second every few seconds while its agent worked. A picture's bytes are dropped from every row read (`transcript::without_pictures`): the model names a picture and does not hold it, and a picture is read from the file when it is drawn. Its subagents' files are kept the same way (`transcript::Subagents`), each read again only once it was written to.
- The cards that come up while a session runs are drawn under the last round, in the list's last item (`render_list_item`; `docs/live-turn.md`, The cards). They are not an item of their own: the list's count is the rounds', and everything that goes by it stays as it is.
- The hover lines under a prompt and a reply are always laid out (`HOVER_ROW_H`) and hidden by opacity, so nothing moves when they appear and the list has nothing to re-measure.
- The markdown view parses under `catch_unwind` (the vendored `parse_content`, UPSTREAM.md 65): the `markdown` crate it parses with (1.0.0) panics on some inputs ("Cannot push to non-parent"), and a panic in a draw or in the view's parse task aborts the app. A text the parser cannot take is shown as it is, in a block of code.
- The moving agent mark runs on the window's clock (`ambient::phase`); in the conversation's list it is a place of its size, painted over from outside the list (`ambient::Marks`), so a step of the clock does not draw the list again.
- A conversation is read as markdown through `chat_md_view`, never `md_view`, which reads a file's or a page's as GitHub does. A sign plain text uses for something else is taken out of what the conversation reads, as a whole construct (`chat_parse_options`), never as a fix for one text. (What markdown a conversation reads, below.)
- The markdown extensions a view is given are made once (`CHAT_MARKDOWN`), never at a draw. A set made anew takes a new revision, and the view parses its text again at every new revision: every text was parsed again every frame, and a selection was gone the moment the mouse let go.

## The end, and what is new

A conversation opens at its end and follows it (`FollowMode::Tail`): the list pins to the end at each layout, and stops when the reader scrolls up. Two things are ours, for prompts and replies alike:

- **Near the end counts as at it.** When more arrives and the reader is within `NEAR_END` of the end and not mid-scroll (no wheel for `SCROLL_REST`), the list is set following again (`set_detail`). gpui alone resumes only at the very end, so a reader a line short of it was left behind. How far off they are is the list's last layout, from before what arrived.
- **Further up, a pill says so.** `Detail::seen` is how much of the conversation the reader has been at the end of (`shape_of`: the rounds, and the items of the last), kept up while the list follows. With more than that and the list not following, "New messages" stands over the conversation's foot (`unread_pill`, rising in and fading out). A click goes to where the new part begins (`unread_show`) and counts it seen. A new round is an item the list can go to. An item part way down a round is not: a mark of no height is drawn before that item (`render_round`, `unread_go`), which says at every frame where it is. With nothing new, and the reader most of a view from the end (`FootPill::at`), the same pill says "Back to Bottom" in a quieter ink and goes to the end (`end_show`); what is new goes before it, and one gives way to the other in its place.
- **The way there is run from where the reader is** (`UnreadGlide`, `glide_step`): each frame the list moves a part of what is left, so the conversation is seen going down and slows onto the place. A way longer than `UNREAD_CAP` is skipped down to that first. A round not drawn yet has no place: the list runs toward it a few frames, which draws what it passes, and is put a little short of it if that does not find it. The move ends at the place, at the list's end when the place cannot come up to the top, or when the reader takes the wheel. Tried and dropped: putting the list a stretch short of the place in one frame and running only that stretch, which read as a jump.

## A message sent, before it is written

An agent writes a prompt to its transcript a moment after it takes it, and one that has to be started first takes a second or more. Until then the message stands at the conversation's end as it left the window (`Workbench::outgoing`, a message a tab; `show_outgoing`).

- It is a round put on the session in `set_detail` (`wear_outgoing`), with `OUTGOING` for its `uuid`, and never on disk. It goes when the transcript has a round written since it was sent, past the rounds there were then, or a prompt withdrawn since. The transcript's round is then the same item of the list, so nothing is spliced.
- A session begun here has no file to read yet: it is a record of our own and an empty conversation to stand the first message in (`begun`; `docs/window.md`, A session begun from a folder).
- A message that did not go (`HubEvent::Sent` with an error, `DriverFailed`) keeps its bubble, and the line under it says "Not delivered" in the danger color, all the time, with the reason under the pointer and the copy button beside it. The next message sent on the tab takes its place.
- `restore_prompt` passes it by: it is not a round the agent was stopped on.
- A slash command gets none. It has no round to wait for.

## The two voices

A prompt's bubble has a tail at its foot on the right, as a message sent has in iMessage: `icons/bubble-tail.svg` in the bubble's color, an absolute child hanging past the bubble's edge.

The bubble stops short of the column's left edge and a reply as short of its right (`REPLY_INSET`), a share of the column, which is as narrow as the panels beside the conversation leave it. A long prompt fills the width it is given, and without the inset it sat edge to edge like a reply. The bubble has no most of its own: it had one, and in a wide column stood further from its edge than a reply from its own.

The bubble is the one item of a row, which shrinks it to the room there is (`min_w_0`). As an item of a column aligned to its end it took the width of its words up to its most, and in a column narrower than that ran off the left edge, with its height still that of the narrow wrap.

## A shell command

A command the person ran in the agent's shell (`Source::Shell`) is a bubble with the command as it was typed in the composer, in the mono face, its first `!` in the link's ink as the composer marks it; under the bubble is what it printed: its output and its stderr, each a block of code as a tool card's body has them, bounded and scrolling in itself. What the agent did after it is in the same round, a turn it took up from there or one a background task's end began, and is drawn under the output as any reply is (`after_shell`): drawn as a round the agent says nothing in, its words were in the terminal alone. While the command runs, the transcript has nothing of its output (both rows are written when it ends), so what it has printed so far is read off the hidden terminal's screen as the screen changes (`driver::shell_output_on_screen`, `read_shell_output`, never in a draw) and stands in the output's own block, which the transcript's output takes over in place: a command that printed a code and a page to sign in at and then waited (`gh auth refresh`) showed only "running…" here until it ended, and the person had to go to the terminal to see what it asked. Before it prints anything, and in a session with no hidden terminal of ours, it says "running…". Tried and dropped: the output in a card of its own, a box around the blocks' boxes; the mark in a column of its own beside the command, as Claude Code's terminal sets it, which put a `!` the command itself begins a line with a step right of the mark.

## Code blocks

A block of code wraps a line wider than its room onto the next, as prose wraps, in the conversation and in a file as it reads, a Quarto chunk and a tool's output included (`CodeBlock::render`, vendored `node.rs`). Tried and dropped: no wrap, a block wider than its room scrolling sideways, where a long line was read a screen at a time.

A block in a list item (a block of code, a quote, a table, a picture, a second paragraph, a nested list) stands at the item's words, its box starting under them, as GitHub sets it: the item is its mark and one column of all it holds (the vendored `render_list_item`), so the blocks follow the words whatever the mark's width ("1." or "10."), with the paragraph gap between them and none over a nested list. Upstream set each block after the first a fixed step in from the list's edge. The code itself keeps none of the item's indent nor the fence's: the parser (markdown-rs) takes both off, as CommonMark has it, and the view draws what it gives. The rendered editor draws its own lines and takes the same indent off itself (`docs/composer.md`, Live markdown).

A table is as wide as its text and no wider, up to the room. Narrower than that, its columns wrap, each down to about two lines of its text and never under its longest word, and past that the table scrolls sideways inside a frame that stays still, with a fade where more lies past an edge, a scrollbar under the pointer, and a selection dragged to an edge scrolling it that way, as a field does (the vendored `render_scroll_table`, `code_drag`). The fade is into the ground the text stands on (`table_ground`): the page's, or the bubble's in a prompt (`chat_md_view_on`). The same holds in a markdown file's pane, and in the rendered editor, whose grid holds its columns the same way and scrolls (`docs/composer.md`, Live markdown). A table's head stands on a shade, the one the rendered editor's has (the vendored `table_head_tint`), so a table reads the same in a conversation and in a file written in. Its frame's corners are round over the shade, the fades and what scrolls under them (the vendored `table_frame_line`, UPSTREAM.md 87; `docs/design.md`, Rules). Fitted to the room, a wide table was cut off at its right and its columns wrapped a word a line; stretched across the line, a table of two short columns read as empty cells.

A table's cells are units of the selection (the vendored `cells.rs`, UPSTREAM.md 85). A drag that stays in a cell selects in that cell alone, down as many of its lines as it goes; a drag from one cell to another takes every cell of the block between them whole, as a spreadsheet and a word processor do; a drag from a cell out of the table, or into it from outside, takes whole rows from that cell's to the table's edge that way. Copied, a row's cells have a tab between them. The view keeps a selection as two points and takes the letters in the band between them across the whole width, which in a table ran through the cells beside the one dragged in. An end of the selection put at a table's height is kept with the table's sideways scroll as it was then and moved by as much as the table has scrolled since, a double click's word too: kept in the window, it landed on other words once the table was scrolled.

Text in a monospace face is set on its face's grid, as a terminal sets it (`snap_to_cells`, vendored gpui's `line_layout.rs`, UPSTREAM.md 2): a character takes one cell, a wide one (CJK) and anything drawn as an emoji two. By the faces' own advances a Chinese character or an emoji from a fallback face is a little wider than two cells, and a box or a table drawn in a block of code with one in it came out with its right edge out of line. This holds for every monospace run: a block of code, inline code, the file editor. A character drawn as an emoji takes two cells here though the terminal gives it one where the program counts one (`docs/channels.md`, The terminal panel): here nothing counts, and two is how wide it is drawn.

## A click on a link

In the conversation and in a file as it reads, a link is followed by the window, not handed to the system as an address (`workbench::link_clicked`, on every markdown view `md_view_in` makes; `link_target` says what the address is). An address with a scheme (`https:`, `mailto:`) goes to the system. Anything else is a path: written outright, from a folder, or as a `file:` address with its percent signs undone. A relative path is tried from the folder of the file showing in the pane, then from the session's folder. A file found is shown in the pane as a click in the tree shows it (`file_preview`), whatever its kind, an SVG included; a folder is shown in the file manager; a path at neither is said under the composer. Before this every link went to `App::open_url`, and a path with no scheme, which an agent writes for every file it names, was an error of the Mac's ("The application can't be opened. -50") in a dialog over the window.

## A right click on a link

In the conversation and in a file as it reads, a right click on a link selects the whole link, not the word under the pointer (the vendored `inline.rs`, `TextViewMultiClickKind::Link`), and the menu is Copy Link, Copy Text and Copy Markdown, in that order (`link_menu_items`, `link_items`), each only where it copies something the ones before it do not: a bare address is Copy Link alone. The address is the link's; the text is the words it shows; the markdown is the link as written, taken from the parsed source (`LinkMark::raw`), so marks inside it stay. A reference link keeps its own markdown, not its definition's. A link from HTML has no markdown, and that choice is left out. The view keeps a right click as a kind and a point and draws the selection from them at each paint, so a link selection is a kind of its own: set as a range only, it was redrawn as the word.

## Copy buttons and times

A block of code has a copy button at its top right while the pointer is on the block: `md_view` gives the toolkit's `code_block_actions` its own `Clipboard` button, and the vendored `node.rs` shows the actions under the pointer only.

Under a prompt's bubble, on the right: when it was sent (`format::stamp`) and a copy button. Under a reply's last line, on the left: the button, then the time of the round's last text item. Both are gpui groups (`prompt-<ix>`, `reply-<ix>`), shown while the pointer is over the prompt's row or anywhere in the reply.

The button copies the markdown as written, not the rendered text: the prompt's words, or `Round::reply_markdown` (the round's text items with a blank line between, tool calls and thoughts left out), read out of the session at the click (`Workbench::copy_text`). A prompt that was not the person's own says whose on the same line ("Another session", "Session"). Tried and dropped: a permanent line under each prompt with duration, tool count and tokens.

## Tool cards and runs

- An Explain button's change between off and on is drawn in motion on the button pressed and no other (`explain_flip`). gpui plays an animation whenever its element is first drawn, so with the animation on every button, each one in a run of calls flashed the accent as the run opened or shut.

- The badge at a card's left is the tool's own name in lower case (`tool_label`; for an MCP tool the last part of its name), then the subject. Its color is what the call does (`tool_badge`, by `ToolKind`): a command gold, a read blue, a search teal, an edit violet, a written file green, the web rose, an agent or a skill the accent, each one of code's inks (`docs/look.md`) on a wash of itself. Anything else is the muted gray. A subagent's calls are drawn the same way. Tried and dropped: a kind badge ("run") beside the name ("Bash"), the same word twice.
- `tool_has_body` says yes whenever a result came back, a Read included. Text shows clipped in the file's language. A picture is read back out of the transcript as a pasted one is (`ToolCall::result_uuid` and `result_index` name the result row and block; `transcript::image_block_bytes` takes the first image inside a `tool_result` block) and drawn as a tile that opens the lightbox.
- A call that is running says what the agent says it is for, in the page's own face (`ToolCall::saying`: a Bash call's `description`, a subagent's), on its card, on a folded run and as the session's activity (`build::turn_state`). Claude Code's terminal sets that line over a running command and takes it away when the command is done, and so does the card: it is then the command again.
- Three or more consecutive tool calls, thoughts between them included, fold into one row (`render_run`): the count, a tally by `tool_label`, the last subject, the total time, and the turning mark with "running…" while one is going. Opened, each call folds on its own. Fewer stay inline. Folding is a switch in Settings, Conversation (`app.fold_runs`, on until turned off); off, every call is a card of its own, and find has no run to open (`run_start` is told the setting).

## Opening a card brings it into view

A tool call, a run or a thought opens over a moment (`docs/window.md`, Motion), and may run past the foot of the conversation. It is moved up until its end is in view, and no further than brings its head to the top, so one taller than the view is read from its start (`Workbench::reveal_now`, `reveal_mark`, `reveal_arrive`).

- The click names what was opened, and for as long as it opens a canvas over it takes its bounds at each draw and the list is moved by what is over. So the conversation moves with the card, at the card's own pace, and there is no second animation to keep in step.
- At the conversation's very end the list hangs from its foot and goes on following it while the card grows a little at a time, so the card grows upward. Its head is then held at the top, by the same step.
- Closing moves nothing, and neither does a card opened by the find bar, which goes to its hit itself.

## The agent's mark

`agent_glyph` turns Claude's starburst (`assets/icons/claude.svg`) and makes it breathe inside a fixed box, so nothing around it moves; Codex's glyph only breathes, on the window's clock (`docs/window.md`, Frames). It moves whenever `is_working` holds (the phase is working or planning): in the status row under the transcript, the top bar, the session rows and the sessions page. The round header's mark is still. Tried and dropped: a mark at the foot of the conversation, one too many beside the status row.

## Find (⌘F)

`find.rs` lowers every prompt, reply, thought and tool call (arguments, output, a subagent's rounds counted against the Task call) once per session load. A query is a substring scan over that, so the answer is what the page shows and needs no index. ↩ and ⇧↩ step from the field, ⌘G and ⌘⇧G from anywhere, Escape closes, and so does ⌘F with the keyboard in the bar. ⌘F opens it from the composer too: the toolkit's field binds the key to a search of its own and, with none, passes it on (a change of ours in `vendor/`; upstream ended the key there).

- Stepping scrolls the hit's round to the top (`ListState::scroll_to`, item offset zero; the list cannot address a point inside an item) and unfolds what hides the item: tool card, thought, folded run (`transcript::run_start`).
- Every hit wears one accent ring (`find_wrap`), faint for a hit and full for the one the bar is on, a folded run with a hit inside included. Tried and dropped: tints and edge bars.
- A live reload recomputes hits without moving the reader (`compute_hits`). Typing lands on the first hit at or after the round in view (`run_find`).
- A search-palette hit opens its session through `open_with_find`, which fills the bar and lands on the round once loaded (`find_pending`). The search index numbers rounds from one, the model from zero.

## Export

`workbench/export_talk.rs`. Export… in a session's menu, and File, Export… and Print… (⇧⌘E, ⌘P) where no file is showing, put up the sheet every file is exported from (`crates/file-view/docs/export.md`), over the window: PDF, image, Word, web page, Markdown. What it is given is the archive's own markdown (`render_md`), read anew from the transcript, with each tool call as one line and no thinking, and with the headings inside a message brought under its round's, so the contents list the rounds. The viewer is one of its own, showing no file (`Viewer::export_words`).

## What markdown a conversation reads

A prompt is typed as plain text (the composer is plain text) and a reply is read in the agent's terminal too, where markdown is not drawn. So the conversation reads GFM less what text sets off by accident (`chat_parse_options`, given to the toolkit's view through its `parse_options_with`):

- No setext headings. A line of `-` or `=` under a line is a line of its own: a person splitting a list with a dash turned the lines above into headings. `---` after text is a rule, as a model writing it means.
- Lines four spaces in are code, as markdown has it and as the composer and a file as it reads show them: in the mono face, their indent kept, on no plate (the vendored `CodeBlock::indented`). Taken for text once, a reply's indented paths read as prose and a star in one turned the rest italic.
- No raw HTML. `<Input>` in a sentence was parsed as a tag and drawn as nothing.
- One tilde is a tilde. "~30% … ~40%" struck the words between; strikethrough takes two.

A construct is turned off here only where prose sets it off by accident and what was meant can still be written another way. Emphasis needs no rule: CommonMark already leaves an underscore inside a word or after a space unclosed.

## The markdown safety check

The smallest panicking input found is a paragraph followed by two `---` lines, which YAML front matter quoted in a Codex tool result produces. The view's own parse runs under `catch_unwind` with whatever options it has (a conversation's, a document's, Quarto's math), on the main thread and in its parse task alike, and a text it cannot take is parsed again as one block of code. Tried and dropped: a check of every text before the view got it (`markdown_is_safe`), a second whole parse on the main thread for each new text, every step of a reply as it streamed in, which did not try the options a Quarto, LaTeX or Typst file is read with.

## Probing

- `EMAKI_GO=toolopen` opens the last `Bash` or `Write` call that is not in a folded run, as a click does; with `EMAKI_SCROLL_DEBUG=1` it prints where the card stood and how far the view was moved.

- A `mouseMoved` `CGEvent` sent with `postToPid` moves gpui's hover without moving the real pointer, so a hover state is one event and a window capture away.
- Mouse-down and mouse-up sent the same way do not reach a click handler in a background window.
