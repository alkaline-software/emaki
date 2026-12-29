# Changelog

Each release has a section here, and `release.yml` puts that section on the GitHub Release as its notes. Write it for the person installing the app, as a numbered list: a topic in bold, then one sentence on what changed for them, with small fixes gathered under **Fixes**. Ten items at most. The reasoning belongs in AGENTS.md and `docs/`.

## v0.8.4

1. **Files as in Sekai**: The files panel has every tool Sekai has for Word, Excel, PowerPoint, PDF, markdown and code, with export, print, spelling and marks on a PDF, and the page, the words, the language and the zoom at its foot. The font list has every font on your Mac with its weights, found by its name in any language, and Font Book's collections. A notebook's cells run in your own Jupyter kernels, and an editor takes several carets at once. A text file is a page with a comfortable width, a deck opens at its first slide, and a table has no spelling marks until you ask for them. ⌘+ sizes the one file it is pressed in, a file another program changed or deleted keeps your words and asks which version to save, and ⇧⌘V pastes plain text (Editor Switch is now ⌥⌘S).
2. **Copilot**: The next words show in gray as you write in a file, from an agent you already use: Claude Code, Codex or Antigravity. It is off until you turn it on in Settings, which says when the one you chose still has to be installed or signed in to, and takes you there.
3. **Usage**: See the tokens every session and project used, a folder with all the projects in it, by day and by model, and what the same work would cost at API prices.
4. **Told while you are away**: The Dock icon counts the sessions that are done or ask for you, and a notification can say so, once you turn it on in Settings.
5. **Export a conversation** as a PDF, a picture, a Word document, a web page or markdown.
6. **Around the conversation**: What you type and do not send is there again after a quit or an update. ⌘F lights the words themselves and goes to the nearest, ⌘K works from the keyboard, ↑ brings back what you sent, ⌘+ and ⌘− size the words, and an attached file opens beside the conversation. A button by the composer takes you back to the end, and the outline and the CLI layout can open by buttons in place of the handles, or by their keys alone, as you choose in Settings. A mode you pick for a new session is for that session alone: each new one begins in its agent's automatic mode, or the one you set in Settings, Agents.
7. **Open a project from the Finder**, or by dropping its folder on the Dock icon.
8. **Long conversations**: They open, scroll and take an answer far more smoothly, in much less memory, and Emaki starts sooner.
9. **A new icon, colors and cursors**, the CLI under its agent's own mark, settings in fewer sections, the same ones as in our other apps, pictures of your files in every view of the file browser, and names of sessions, projects and computers written where they stand.
10. **Fixes**: Spelling is checked in the language you write in, Emaki asks before it quits while sessions work and an update waits for them, a session you open is shown in the sidebar and no folder shuts while you look, settings open at their first section, a message with a numbered list no longer hangs at Sending, the display stays on while a resumed subagent works, the five-hour and seven-day limits are always the account's latest, an edit to a remote file that could not be sent waits for the connection, ⌘⌫ and the other keys for a line go by the line you see, a menu stays under its button as the window is resized, tables open at 100%, a narrow page's handle keeps clear of the scroll bar, the "/" and "@" lists turn with the wheel and every list that goes on shows its bar, unsaved files are asked about however Emaki is quit, ⌘F goes to a match deep in a long turn, the window no longer stops redrawing after the system's appearance changes or a panel closes, Save As writes the file, ⌘F in a PDF or a deck keeps your typing, a link to a heading or a line goes there, and what a second press should close is closed, scroll bars keep clear of round corners, and a button on a lit row, tab or card brightens with no second highlight behind it.

## v0.8.3

1. **Your messages stay sent**: A message Codex, Antigravity or Pi is already working on no longer comes back to the composer, and one sent as the context compacts stays in the conversation.
2. **Office files**: Word, Excel and PowerPoint files open in the file panel laid out as Office does, and can be edited there, with the tools most used.
3. **Files**: Rendered and raw, save, undo and find stand in one row beside the file's name, over slimmer tool rows; code is colored and formatted in many more languages, fetched as you need them; and a file with changes asks before it closes.
4. **Navigation**: The files panel's foot lists the headings, pages or slides of the file you have open (⌥⌘N).
5. **Codex**: Modes, models and efforts are switched in the middle of a session, its questions show as cards, commands left running are listed under the composer, and Default is now called Approve for Me.
6. **Rewind**: Long messages and ones with pictures or files can be rewound, and return to the composer whole.
7. **Icons and fonts**: Files and folders have new icons, and fonts beyond the basic ones download when you pick them, Chinese ones by themselves on a computer that reads Chinese.
8. **What's new, at a glance**: Tasks, pages and notices you haven't opened have a color and a dot, for every agent.
9. **Lighter**: Long sessions, large repositories and long lists stay quick, and a window at rest uses almost nothing.
10. **Fixes**: Nothing lights up under another app's window, Chinese punctuation shows as typed, tooltips no longer flash and go, one setting that cannot be read no longer resets the others, approval cards show what is being asked, and limits and context match each agent's own figures.

## v0.8.2

1. **Pull All Repos**: A GitHub button on the sidebar's computer band pulls every project that is a git repository and is behind, pressable only while one is; a project's menu has Pull, and the branch button in the files panel shows a dot while there is something to pull.
2. **Folder views**: Open a Project, Attach and the picture's panel show a folder as a list, in columns or as icons, as the Finder does, chosen at its top or with ⌘1 to ⌘3, the columns sliding across as you go in and out.
3. **System file browser**: Settings, Files can have this computer's folders and files chosen in the system's own dialog; a remote computer's stay in Emaki's panel.
4. **Files kept in place**: A file left open in one project is where you left it when you come back from another project's tab, drawn at once if you were away a short while.
5. **Fixes**: Delete and Move to Trash are red in every right-click menu, ↓ in the composer moves on from the start of a wrapped line reached by ↑, the layout's handle at the conversation's edge no longer goes and comes back as the pointer nears it in a narrow window, the files panel's Collapse All Folders wears the sidebar's collapse icon and is pale while no folder is open, a chosen row's icon in the opening panel is white on the accent, and the path's and the computer's menus open under their buttons, lined up with them.

## v0.8.1

1. **Emaki in two windows**: A session open in both the installed Emaki and another copy stays with the one running its turn, and moves to the other once that turn is over and you send something there.
2. **Chinese and Japanese**: An input method's candidates stand by the caret when you type at the end of a draft scrolled out of sight.
3. **PDFs**: A right click on a word selects it, so Copy is in the menu.
4. **Fixes**: A session no longer shows as working after a monitor runs out of time, the fields on the new agent page are clear in the dark appearance and plainer in the light one, and the attach button shows in the dark composer.

## v0.8.0

1. **Pi**: Pi joins as the fourth agent, with its sessions kept, searched and continued from the window, and works with a ChatGPT plan, an API key from most providers, or a model on your computer.
2. **Your own agents**: Say what an agent should do and how you can tell it is done, pick who builds it, and Emaki starts a session that makes a Pi agent of your own, with a check that runs before it finishes.
3. **Agents page**: The popular agents, your Pi family and GitHub each have a part of their own, with cards that go sideways.
4. **Codex updates itself**: On a Mac and Linux, a newer Codex is brought in without asking where nothing running is disturbed; on Windows, the Agents page has the command to run.
5. **Shell commands**: A message that starts with `!` runs as a shell command in every agent, and its output shows in the conversation.
6. **Chinese and Japanese**: Option with the arrows and a double click go word by word, input methods work in both terminals, and English words among Chinese are spell-checked by themselves.
7. **Emaki beside your work**: Other Alkaline Software apps can show a folder's sessions as a panel in their own window, once they have a place for it.
8. **iCloud Drive**: It is pinned in Open a Project, with each app's folder under its own name.
9. **The window**: The files and terminal buttons stay in place on every page, and an empty sidebar has a small handscroll.
10. **Fixes**: Dollar amounts are no longer read as math, a connected computer no longer stays at Connecting… after the window is reopened, artifacts published by subagents are listed, projects are shown by their folder's own name, and the tab strip scrolls to the whole of a new tab.

## v0.7.0

1. **Antigravity CLI**: Google's coding agent joins Claude Code and Codex, so its sessions are kept, searched and continued from the window, with its models, thinking levels, limits and questions.
2. **Every agent is its own CLI**: Codex and Antigravity sessions run in their CLI as Claude Code's do, so switching between the rendered view and the CLI never restarts anything, and their notices, background work and questions show the same way.
3. **Agent updates**: When an agent that doesn't update itself has a newer version, the Agents button shows a dot and its card updates it in one press.
4. **Rewind**: Rewinding in Claude Code is followed in the window, and each of your messages has a rewind button.
5. **Two inputs in step**: What you've typed and attached moves between the composer and the CLI's input when you switch layouts.
6. **Questions**: The question card has a tab for each question and a review page, for all three agents, and stands clear of the panels' edges.
7. **Connected Devices**: A computer's sign-ins slide out from its Credentials button, Antigravity's among them, and one not signed in is pressed to sign in.
8. **Rendered editor**: Code blocks have a copy button, a link's right click copies it, and a table's row numbers and column letters stay with the cells, with a small bounce at the edges.
9. **Fixes**: "@" lists files that start with a dot, renaming in the sidebar no longer opens a sheet, background work keeps a session blue and the display awake, the status line uses your mono font, a connected computer comes back after either Mac sleeps, Esc and Option keys reach the CLI, working sessions keep their places in the sidebar, and a message taken back right after sending no longer shows twice.

## v0.6.2

1. **One folder for the studio's apps.** Emaki keeps its data in `~/.alkaline/emaki`, beside the studio's other apps, and moves it there by itself the first time it opens with no other Emaki running; sessions, settings, your picture and the status line follow it.
2. **Failed checks are told.** When the daily check for updates cannot reach GitHub, About says so, and the words go once a later check gets through.
3. **Fixes**: A long note beside Updates ends in an ellipsis instead of running under the button, the note fades out in full, and the status line, the sidebar and the index do less work as they go.

## v0.6.1

1. **Sleeping computers**: A connected laptop that sleeps shows as Asleep at once, with what wakes it, one that is off or away shows as Out of reach, and either connects within moments of waking.
2. **Home page**: Your computers are tabs over your recent projects, with a + that opens Connected Devices, and nothing on the page moves as you switch between them.
3. **Stopping a message**: Esc right after sending, in either view, puts the message back in the box and takes it out of the conversation as Claude Code does, and one taken back no longer stays after a command or a compaction.
4. **Shell commands**: A `!` command's output shows while it runs, so a sign-in code is there to copy.
5. **Settings**: The Updates row's notes stand beside its name and fade, and signing an agent in on a connected computer no longer pushes the page down.
6. **Fixes**: A connected Mac does less work each second while linked, and the window waits on a sleeping computer with less waking.

## v0.6.0

1. **Open a Project**: ⌘O opens Emaki's own panel on this computer or a connected one, with your pinned and recent folders, the files panel's moves and menu, and the system's hidden files left out; the project you pick moves to the sidebar's top with a new session.
2. **Home page**: The handscroll is a banner over the greeting, the computer is chosen beside it, recent projects stand two to a row and can be removed from their corner, and the Emaki button or ⌘⇧H goes home and back.
3. **Connected computers**: The computer switcher at the sidebar's foot is remembered across launches and shows its link on the network icon, GitHub can be signed in on a connected computer for git there, and a computer set up again or replaced under the same name says its key changed and can be trusted from its row.
4. **Remote sessions**: Projects whose folder is gone and temporary sessions are put away on connected computers too, a poor connection no longer loses rows of their copy, and "@" paths are colored there.
5. **Git**: The changes view handles renames and every case GitHub Desktop does, and a pull blocked by local changes offers to stash them and continue.
6. **Rendered editor**: It has find and replace, and a code block in a list item is indented with the item.
7. **Composer**: Bullets are hairlines drawn once the space after the dash is typed, a list item starts with a capital, and one click no longer selects a paragraph.
8. **Files panel**: A folder under the pointer offers New File and New Folder, Collapse All comes first in its head row, and names with numbers sort as a person reads them.
9. **Code colors**: C++, Swift, C#, GraphQL, Protobuf and CMake are colored.
10. **Fixes**: Sheets and menus stay clear of the window's buttons, a short agent terminal keeps its prompt, code at a line's edge sits flush with the text, attachments follow Finder's order, and the opening panel and home page draw with less work.

## v0.5.6

1. **Sidebar**: New Session and the pair of All Sessions and Agents are small cards on one line, the page that shows lit on a plate that slides between the two, and a second click on the lit one closes its page; the collapsed sidebar has the same pair.
2. **Fades**: The sidebar, the files tree, a file and the conversation fade at their top and foot wherever there is more to scroll to.
3. **Wide tables**: In the rendered editor a table too wide for its place keeps its columns readable and scrolls sideways, as it does in a conversation, and a table's header is shaded in both.
4. **Selecting in tables**: A drag inside a cell selects in that cell alone, a drag across cells takes them whole, and copied cells come with tabs between them.
5. **Typing in tables**: A key typed in a large table lays out its own row and no longer the whole table, about ten times faster.
6. **Files panel**: A double click on its divider fits the branch's name and the count of changes as well as the tree.
7. **Source editor**: The margin of line numbers is narrower and stands on the pane's own ground.
8. **History**: A commit's files have a divider to drag, and a long path is cut clean with the whole of it on hover.
9. **Rust files**: A `.rs` file wears Rust's gear and R in place of the crab.
10. **Fixes**: A scrolled table's corners stay round, compared pictures stay inside their plate, a click in the composer's padding places the caret, JetBrains Mono's name fits its tile in Settings, and the fonts there are in a new order.

## v0.5.5

1. **Sidebar**: New Session, All Sessions and Agents share one line, and your projects are one list with the pinned ones first, moving into place when pinned or let go.
2. **Put away**: Archived, Temporary, Hidden and Trash are a line of buttons at the foot of the projects, each opening its list over the line.
3. **Collapse all**: A button beside the computer's name folds every open project, and what is open or shut stays so after a relaunch.
4. **Tooltips**: Buttons in the sidebar name themselves and their shortcuts on hover again.
5. **Click to the letter**: A click on a rendered block in a markdown file puts the caret on the letter clicked and keeps the page where it was.
6. **Column colors**: The files tree, the file and the conversation each stand on a ground of their own, a step apart, in light and dark.
7. **Lists**: A second Return on an empty list item, or Return then Backspace, moves it out a level on the same line, with the caret where the text will go.
8. **Quarto attributes**: A long list of a block's attributes shows a short form and opens in full on a click.
9. **Fixes**: The editor no longer crashes when typing at the end of a wrapped line, ⌘B with nothing selected toggles the sidebar instead of adding marks, a wrapped address in inline code stays inside its plate, HTML blocks have room inside their box, and a second click on a sticky folder closes it.

## v0.5.4

1. **Typst and LaTeX**: A `.typ` or `.tex` file, and a Quarto file's Typst or LaTeX blocks, read in the rendered editor as markdown does, their code folded into a quiet row that opens on a click and folds back with Esc.
2. **Links**: Links in the rendered editor and the composer open on a click again, addresses written out bare included.
3. **Style keys**: ⌘B, ⌘I, ⌘U, ⇧⌘X and ⇧⌘C take off what they put on with live markdown off too, and use Typst's or LaTeX's own marks in those files.
4. **Single click**: A click on a formula, a callout or the header of a markdown file puts the caret where you clicked, with nothing selected and no scrolling.
5. **Carets**: The arrow keys, ⌥ with them and Home step past a list's markers as the layout draws them.
6. **Blank lines**: A new blank line is a whole line tall, and a selection marks blank lines as it marks words.
7. **Sticky folders**: The files tree holds the folders you are scrolling through at its top, as VS Code does.
8. **Fixes**: Stars between digits, as in 16*0.9, are no longer read as italics, and typing in a Typst or LaTeX file does far less work.

## v0.5.3

1. **Rendered editor**: A markdown or Quarto file is written in as it reads, its bold, code and tables drawn as you type and their marks shown only where the caret is, with ⇧⌘V to the raw editor.
2. **Live composer**: The composer draws markdown as you type, with a setting to turn it off, and shows slash commands, @ files and ! commands in monospace.
3. **Code**: ⇧⌘C turns words into code and code back into words, as in Slack, in the composer and in both editors.
4. **Custom fonts**: Any font on your computer can be the chat, CJK or monospace font, down to one of its weights, and a CJK font is named in its own language and in English.
5. **Inline code**: Code among words is a little smaller and lighter with more room around it, and a block of code follows the editor's text size.
6. **Usage limits**: When Claude Code says a usage limit is reached, its warning stands over the composer.
7. **Moving pictures**: GIFs and animated WebPs play a frame at a time, so a large one no longer takes gigabytes of memory.
8. **Speed**: An open session no longer redraws the window while nothing moves, and typing in a long markdown file lays out only what changed.
9. **Questions**: A question's choice with a preview is taken in one click, and its first choice is no longer selected by mistake.
10. **Fixes**: The working line shows during /compact, a selection stays in the pane it began in, a deleted file's preview closes, symlinks are marked in the file tree, and the memory report is gone now that memory holds steady.

## v0.5.2

1. **Memory**: Pictures are let go when what shows them closes (a tab, the lightbox, a file, the composer's chips), and thumbnails are decoded small, so Emaki no longer grows by gigabytes over a day.
2. **Code blocks**: A long line in a code block wraps to the width of the conversation or the file pane instead of running off its edge.
3. **Fixes**: Selecting from the start of a wrapped line takes its first letter, and an input method's candidates stay in place while you type.

## v0.5.1

1. **Memory reports**: When Emaki holds more than 3 GB of memory, it saves a report for its developers and says so over the composer, with a button to the file.
2. **Wide tables**: A table wider than its room keeps its columns readable and scrolls sideways, fading at the edge that is cut, in a conversation and in a markdown file; a small table is only as wide as its text.
3. **Signing in on another computer**: An agent that can be signed in on a connected computer is a Sign in button beside its mark, and one that cannot yet says to connect first.
4. **Files that move**: A file open in the pane follows when the agent or the Finder renames it or a folder above it.
5. **Fixes**: A rare hang when a session's terminal closed, a picture that could not be read no longer reloads its whole transcript without end, and the window no longer waits on a system command while it checks Claude Code's processes.

## v0.5.0

1. **Connected Devices**: Work on another Mac or Linux computer from this one over ssh: its Claude Code and Codex sessions are copied here, listed and searched with the rest, and you type to them as to one here.
2. **Remote sessions**: A session on another computer has its CLI layout, terminals, files panel and git there, its files kept the same on both computers.
3. **Addresses**: A computer is one entry however it is reached, by its name on your network or from anywhere over a private network, each address with its own Connect, one used at a time.
4. **Sign-in there**: Each agent's mark shows whether it is signed in on that computer, and a click signs Claude Code or Codex in from here in your browser, with a button to cancel.
5. **Names**: A computer takes its own Computer Name, can be renamed, and comes back with its name and sessions when removed and added again.
6. **Sidebar**: The sidebar is two cards, the open computer's projects and a row for each other computer, with its addresses to connect by when it is not connected.
7. **Moved folders**: A project follows a folder that was renamed or moved, with undo.
8. **Session groups**: Archived, Temporary and Trash stand beside Projects, and All Sessions is in sections.
9. **Look**: List rows have room above and below, monospace text lines up on a grid, and a Chinese font can be chosen behind the chat font.
10. **Fixes**: Rounds that went missing until relaunch show at once, Codex's approvals and forms come up as cards, Claude Code's trust question no longer holds messages, and scrolling stays in the area it began in.

## v0.4.3

1. **The tray**: What waits on you, a message that cannot get through or a decision the agent asks for, stands in one card over the composer with its buttons always in view, and the agent's working line stands under it.
2. **Toggles**: Artifacts, background agents, monitors, commands and Claude Code's notices are small toggles under the composer, off until pressed, each opening its card at the end of the conversation, with a dot on what is running or unread.
3. **Monitors and notices**: Monitors the agent starts are shown with what they report, and Claude Code's own notices, such as a usage limit coming up, wait behind the bell.
4. **Sending**: A message shows as sent only once it has left Claude Code's input, and one held behind an open panel says so, with a button back to the input.
5. **Codex limits**: The limits row reads Codex's limits for every model, the chosen model first, and says when a model is at capacity or usage is blocked.
6. **Folders**: A project folder in the sidebar takes the color of its most pressing session, in place of a separate dot.
7. **File links**: A link to a file in the conversation opens the file beside it.
8. **Changes**: The divider beside the changed files can be dragged, or double-clicked to fit, long names end in an ellipsis, and a file that cannot be shown says so.
9. **Icon and About**: The icon's background carries a touch of periwinkle, About shows 絵巻 beside the name, and the settings gear wears a dot while an update waits.
10. **Fixes**: Cards scroll from anywhere without jumping back, a picture that failed to load is tried again, a question Claude Code asks when a session resumes is shown, and line wrapping keeps punctuation with its words.

## v0.4.2

1. **Outline summaries**: A switch of its own in Settings, Model calls turns off the outline's labels and summaries while keeping the outline, and each agent has a model to choose for them, from the agent's own list.
2. **Outline labels**: Each round is labeled by what came of it, not by repeating what was asked.
3. **Session summary**: Summarize session, under the outline, writes a summary in bullets and heads the outline's rounds with sections; Update brings it up to date from the new rounds alone, and Hide puts it away.
4. **Sticky days**: In the outline, the next day pushes the one pinned at the top up and out as it comes.
5. **Comparing changes**: The lines can be selected and copied, and a right click expands the whole file or collapses it again.
6. **Bullets**: Lists in the conversation and in files show a thin line in place of a dot.
7. **Fixes**: Find in the file's editor goes straight to a single match in a long wrapped line, and the window can no longer be made too short to show the outline.

## v0.4.1

1. **Shell commands**: A message that starts with "!" runs as a shell command in the session's folder, and the conversation shows it with its output.
2. **Editing in the terminal**: In the shell terminal a click moves the cursor in what you are typing, ⌘A selects the paragraph you are typing, and Backspace or a letter replaces a selection inside it, as in the composer.
3. **Terminal text**: The cursor sits right after the last letter on lines with emoji or prompt symbols, and an emoji no longer covers the character after it.
4. **Terminal resizing**: Widening the shell terminal joins lines that wrapped back into one, as other terminals do.
5. **Composer**: In a narrow window the mode, model and effort pills fold into round buttons, so the send button stays inside the composer, and their lists open beside them.
6. **Status dots**: A session shows blue while it works or runs something in the background, green for 30 minutes after it finishes, then gray, and Keep the display on holds only while one is blue.
7. **Files panel**: The files panel stays open or closed across launches.
8. **Branches**: The publish button is now Push, and pointing at it shows where it pushes to.
9. **Fixes**: Fixed a crash in the editor after paging through non-ASCII text, a crash in the terminal on resize with wide characters, and freezes while reading large files, running git or checking spelling; the folded sidebar's edge and tooltips are fixed, and closing and reopening the window no longer starts its background work a second time.

## v0.4.0

1. **CLI layout**: A seam in the margin at the right of the conversation switches a session between the rendered conversation and the agent's own terminal, which takes the conversation's place in the same column (⌘⇧L).
2. **Outline**: The outline slides out of the conversation's left edge as a drawer, from a seam in the margin, in the rendered layout; the two seams show while the pointer is over their margin.
3. **Panels**: The files and terminal buttons are plain icons with an accent line under those that are open, a new Panels section in Settings puts them, the outline and the layout switch on the side you choose, and the files panel stays open or closed across every session.
4. **Collapsed sidebar**: Put away, the sidebar fades into a narrow rail of icons, with the window's buttons stacked at its head on a Mac: search, New Session, All Sessions, Agents, and Projects, which opens your projects beside it; it opens only when you click its button.
5. **New Session**: Pressing New Session again on the new-session page takes you back to where you were.
6. **Keep the display on**: The screen also stays awake while a session waits on a command or subagent it left running in the background.
7. **Shortcuts**: A new Shortcuts section in Settings changes the keys of the window's commands and of the file editor's Sublime Text commands, refuses keys already taken, and has a button to put each one back.
8. **Shell terminal**: A drag scrolls past the terminal's edge, ⌘A selects everything, Shift with the arrows (and ⌥ or ⌘) selects from the cursor, ⌘↑, ⌘↓ and ⇧ with the page keys scroll back, and a file dropped on it is typed as its path.
9. **Settings and home**: Settings has fewer sections in a clearer order, and the handscroll over the greeting is the website's, in its own fixed colors.
10. **Fixes**: A session left open in its terminal no longer shows as waiting for you hours after its last turn, and the files panel has a lighter background, set apart from the outline.

## v0.3.2

1. **Lighter and faster**: Emaki uses a fraction of the CPU and power it did while an agent works, and a long session or a large file no longer slows the window down.
2. **Math and documents**: Formulas are set by Typst, LaTeX and Typst files read the way Quarto files do, and Quarto's callout options, margin column, theorems and numbered sections show as they should.
3. **Sublime Text keys**: The file editor takes Sublime Text's keys for lines, comments, case, brackets, folds and find, only while you type in it.
4. **Rendered or raw**: ⇧⌘V switches a file between its two views from anywhere in the window, and Settings, Files says which one files open in.
5. **Trash**: Emptying the Trash removes every copy of a session, so none comes back as archived, and deleting a running session waits for it to stop.
6. **Keep the display on**: A switch in Settings, General keeps the screen awake while a session works; it is off unless you turn it on.
7. **Menus**: Every right-click menu has an icon for each choice and groups set apart by lines that show in the dark appearance, and projects and folders have Copy Path.
8. **Choosing sessions**: ⇧ and a click on the All Sessions page chooses every session or project in between, and Archive is offered only for sessions that are not archived.
9. **Fixes**: The editor's find starts at your selection and leaves the cursor on the match; ⌘←, ⌘→ and the arrow keys stay on the right row of a wrapped line; a new tab's conversation fades in; the shell terminal opens a tab when it has none; Escape closes the composer's find; on Windows the window opens where you left it instead of a little lower each time.

## v0.3.1

1. **Windows installer**: No more wizard: a picture of Emaki while it installs, then the app opens, and updates come in the same way; a copy from v0.3.0 moves over by itself.
2. **Signed for Windows**: The Windows build is ready to be signed and offered in the Microsoft Store, so SmartScreen stops blocking it once the accounts are in place.
3. **Terminal keys on Windows and Linux**: Both terminals take keys as Windows Terminal and GNOME's terminal do: Ctrl and a letter go to the shell or agent, Ctrl+Shift+C and V copy and paste (Ctrl+C and V too on Windows), Ctrl+Shift+T and W open and close tabs, and Ctrl with an arrow or Backspace moves or deletes a word.
4. **PowerShell**: The terminal on Windows opens PowerShell, so the install commands on the Agents page run as written, and a new tab finds what was just installed.
5. **Claude Code on Windows**: Its setup step gives the line that adds Claude Code to your PATH, which its installer leaves out.
6. **Linux updates**: Emaki installed from the .deb updates itself after asking for your password.

## v0.3.0

1. **Languages**: The window in eight languages, English, Simplified and Traditional Chinese, Japanese, Korean, French, German and Spanish, picked with flags in Settings; the AI era's terms (model, agent, token, prompt) stay as they are.
2. **Windows and Linux on ARM**: Installers for ARM as well as x64, and the updater fetches the one for your machine; Windows installs in one step, needs no Visual C++ runtime and opens no console window beside the app.
3. **Linux**: On Ubuntu and other GNOME desktops the window has its own minimize, maximize and close buttons and resizes by its edges, and the dock shows Emaki's icon.
4. **Pictures in markdown**: Pictures from the web and from the file's own folder show in a markdown file as it reads, and GIFs move.
5. **Video and audio**: Common video and audio files play in the file's pane on a Mac and Windows.
6. **Structure**: The files panel has the shown file's headings at its foot, folded until opened; a click brings the heading into view a third of the way down.
7. **Quarto**: .qmd files have an icon, and their R and Python chunks are colored in the editor and as the file reads.
8. **Settings**: A Conversation section with switches for Explain, the outline panel and folding runs of tool calls; eight sections in all.
9. **Spelling**: Marks in a file's editor are underlines as in the composer, with no card on hover, and the check finishes while the window is busy.
10. **Fixes**: Text is no longer selected by moving the pointer after resizing a window; the Windows scrollbar is thin and steady at the ends; the monospace font tiles fit their samples; a fold arrow appears only where it hides something.

## v0.2.9

1. **Settings**: A window of its own, with Text Size as a section of whole-point presets and a Custom size per place; Escape closes it.
2. **Trash**: Deleted sessions wait in a Trash at the foot of the sidebar and of the sessions page for 30 days, with Put Back, Delete Now and Empty Trash; Delete takes any session, a running turn stopped first, and every confirmation says one line or none.
3. **Repositories**: A folder of checkouts shows the one in use on a button before the branch, with a list to switch; the count, the branch list, the comparison and the commit are that checkout's, each keeping its own commit words.
4. **Branches**: Delete Branch on a branch's right click, never for the default branch, with a tick that also deletes it on the remote; View on GitHub at the foot of the branch list.
5. **Editor**: Pairs close as their open is typed and wrap a selection, as in VS Code; find with case, whole word, regex and replace; ⌘F finds in a file as it reads.
6. **Spelling**: Markdown, Quarto and plain text files are checked in the editor as the composer is, in the same language, with corrections on a right click.
7. **Panels**: ⌘⇧F for the files panel and ⌘⇧B for the sidebar; a panel put away for a narrow window comes back when it is wide again, and the panels give way by rank.
8. **Attachments**: Thumbnails for TIFF, HEIC and other pictures, and attachments as even rows of pictures and file tiles by kind.
9. **Fixes**: The figures over the sessions page fit a narrow width; question cards stack their buttons when narrow; chat markdown no longer reads setext headings, indented code or HTML; a selection in the transcript stays on release; drafts belong to the Emaki that wrote them.

## v0.2.8

1. **Accents**: Periwinkle, the blue of emaki.lol, with orchid, rose, amber, moss, jade and teal beside it in Settings, Appearance; terracotta and graphite are gone, and the icon's rolls are periwinkle.
2. **Settings**: Groups of rows on cards, a switch for what is on or off, and every section fits without scrolling.
3. **Artifacts**: The pages an agent publishes are listed over the composer, each a click from opening, and a background agent sent more work shows as running again.
4. **Changes**: The Changes sheet shows a changed picture before and after, side by side, and making or switching a branch, pulling, reverting and restoring are no longer refused while an agent works.
5. **Sessions**: A conversation Claude Code moves into a background session stays one session in the sidebar, with the composer reaching it, and the agent terminal pastes screenshots.
6. **Dictation**: Moved out of Emaki into Kotoba, the studio's dictation app, which types into the composer as into any field.
7. **Fixes**: A selection dragged to the edge of a wide code block scrolls it, and the light terminal's diff and Copied note are soft on the cream.

## v0.2.7

1. **Dictation Anywhere**: The shortcut starts and stops dictation in any app, pastes the words where you type and puts your clipboard back, with a pill at the top of the screen while it listens; allow Accessibility from Settings, Dictate.
2. **Dictation in Emaki**: Writes into the field you are in, a file's editor included, not only the composer.
3. **Preferences and Terms**: Your own post-processing instructions in plain words, and names spelled exactly as you save them, capitals and all, added several at once.
4. **Post-processing**: Numbers said in words become digits, and lists become lists, when asked.
5. **History**: The folder is a click away, and a shorter time trims it at once.
6. **Performance**: Long sessions open about four times faster.
7. **Fixes**: Settings, Composer shows the send keys as keys, and Esc canceling dictation no longer plays the stop sound.

## v0.2.6

1. **Post-processing**: A small model on this Mac (Qwen3.5 4B, 2B or 0.8B) removes hesitations, applies corrections, mends grammar and makes lists, in any language, without translating; turn it on in Settings, Dictate.
2. **Dictation Settings**: Two lists, Speech to Text and Post-processing, each showing the model in use, with several downloads at once.
3. **History**: What was said is kept on this Mac for as long as you choose, with a window to look back and copy it, as heard or post-processed.
4. **Dictation Keys**: A modifier tapped alone, such as Right ⌘ or Fn, starts and stops it, Esc cancels, and the chimes are softer.
5. **Agents Page**: Steps for this machine only, and GitHub in place of GitHub Desktop.
6. **Controls**: Every button has an icon, and a switch turns at a click anywhere on it.
7. **Fixes**: Sessions order by when they last did something, a tooltip no longer outlives its sheet, text stops selecting after a click in the Changes sheet, and a window over Settings scrolls.

## v0.2.5

1. **Dictation**: Talk into the composer with the microphone button or ⌘⇧D; a model downloaded in Settings, Dictate (Qwen3-ASR or Whisper) writes it down on this Mac, Chinese and English mixed, Mac only.
2. **Changes**: The Changes sheet commits the files you tick and has a History tab to browse, undo or revert commits, with Push, Pull and Fetch beside the counts.
3. **Settings**: A page a section, Off and On for every switch, a field for dictation's key with Reset, and an About page.
4. **Codex**: Sessions are archived, unarchived and deleted through Codex itself, and an archived one is unarchived from its menu in the sidebar.
5. **Agents Page**: Walks through installing git and each agent and signing in, a numbered step at a time, for the system you choose.
6. **Cards**: Cards that come up while a session runs stand at the conversation's end and scroll with it, and a dialog's tabs sit in a strip with arrows.
7. **Left Running**: A Claude Code left running after its terminal closed is named as such, with a button to stop it and continue here.
8. **Fixes**: Square corners past rounded panels, sheets, menus and cards, and Codex's usage limits.

## v0.2.4

1. **Every Question Shown**: A question Emaki has no card for, such as Claude Code asking whether a new folder is trusted, comes up on the terminal card and no longer waits unseen.
2. **Selection**: Sessions in the sidebar are selected together with ⌘-click, ⇧-click or a dragged rectangle, across projects, and archived or deleted from their menu; a project's menu does the same for its sessions.
3. **Changes**: The Changes sheet selects files the same ways, has a right-click menu, discards several files at once and closes with ⌘W.
4. **Files**: A markdown file's YAML header shows as a table of its fields over the text.
5. **Fields**: ⇧↑ and ⇧↓ select to the start and the end in every one-line field.
6. **Fixes**: A question card's buttons are pills with an icon, and a table column no longer breaks a word in its middle.

## v0.2.3

1. **Sidebar**: Every project is listed and scrolls, pinned projects stay above the rest, and projects are selected together with ⌘-click, ⇧-click, a dragged rectangle or ⌘A, then opened in Finder or hidden; hidden projects and temporary folders sit under their own headings.
2. **All Sessions**: Projects unfold in place with their dates, archived projects have a section, and sessions are selected by project or one by one, then archived or deleted; Archive checks Emaki's copy first, Delete moves every copy to the Trash, and nothing in a project's folder is touched.
3. **Conversation**: An agent's progress notes show as part of the reply, a running command says what it is for, and a wide code block scrolls sideways instead of wrapping.
4. **Navigation**: "New messages" scrolls to the new part, a project opened near the foot of a list scrolls into view, and a session begun by `/clear` opens with it.
5. **Fixes**: Stray lines around the logo in About, and a `/clear` session no longer flashes under a stray folder.

## v0.2.2

1. **Word Documents**: Open as pages and can be written in: type, select, style, format, undo and save with ⌘S, on WordCraft's engine; try it on a copy first, since a save rewrites the file.
2. **More Files**: PowerPoint slides drawn as they look, Excel number formats, PDF pages sharp at any width, HTML in the system's web view, and Parquet as a table with each column's type and the row count.
3. **Files Panel**: Works like a file manager: drag files in from Finder, drag rows to move them, cut, copy, duplicate, remove with ⌘⌫, and take it all back with ⌘Z; files, folders and sessions rename in place.
4. **File's Pane**: Takes over the conversation's room with the enlarge button, opens a file as it reads rather than as source, and tables keep their heads in view and select blocks of cells.
5. **Explanations**: Explanations and outline labels come from the session's own agent, Haiku for Claude Code and Codex's light model for Codex.
6. **Home**: ⌘↩ or the send button with nothing typed starts a session, each agent's page links to its sessions, and the composer's draft survives closing the window.
7. **Fixes**: The keyboard is no longer lost after a file closes, ⌘W closes a file or a tab before the window, pages no longer blink when the pane is resized, and Settings has an About section.

## v0.2.1

1. **Look**: The sidebar and a thin frame in graphite around a page near white, and in the dark appearance a darker page in a lighter frame.
2. **Fonts**: Eight chat fonts and four monospace fonts built in, and one font size for the conversation, the file editor and the terminal.
3. **Format on Save**: Ten languages: R, Python, Rust, Go, C and C++, TypeScript, JavaScript, JSON, Markdown and TOML, off until you turn it on.
4. **Conversation**: A message shows the moment it is sent, a prompt's bubble has a tail, tool badges are in color, and `/clear` is followed to the session it starts.
5. **Projects**: Pin a project to the top of the sidebar, start a session in the current project with ⌘T, and choose a folder with ⌘O.
6. **Files Panel**: ⌘A selects everything, a drag over the rows selects the ones it covers, and a right click in the editor selects the word under it.
7. **Codex Alone**: With Claude Code not installed, a light Codex model writes the explanations, and the home page points to the Agents page when no agent is installed.
8. **Settings**: Shorter: one Spelling Check entry with its languages, flags on the languages, icons on the themes, fewer notes.
9. **Fixes**: "New messages" glides to the end, buttons and menu rows show in the dark appearance, and a small window shows one panel at a time.

## v0.2.0

1. **Codex**: Codex joins Claude Code: its sessions are kept, read and searched, and you can start, continue and stop one from the window, with its approvals, questions and plans on the same cards.
2. **Agent Terminal**: Codex's own terminal is on the terminal panel, joined to the same session, so a turn typed there shows in the conversation and the other way round.
3. **Agents Page**: ⌘E says which agents are installed and signed in, with the commands to set one up and a shell beside them.
4. **New Sessions**: The agent is chosen on the strip under the composer, with its mode, effort and model as lists there and in Settings, New sessions; the mode pill opens a list for Claude Code too, in each mode's color.
5. **Usage**: The row under the composer shows context and usage for Codex, with whatever windows its plan has, and each agent has its color, Claude's terracotta and Codex's green.
6. **Tabs**: Keep a readable width and scroll once they no longer fit, the one you are on stays in view, and ⌘ shows 1 to 9 on them.
7. **Branches**: Fetch, make a branch from the list, publish a local one, and see how to sign in when the remote refuses.
8. **Motion**: A plan is shown on its approval card and stays in the conversation, and tool calls, thoughts and rows open and close in motion.
9. **Fixes**: The archive is a folder an agent, moved into place at launch; a session begun from a folder no longer ends with "No conversation found"; lists in the dark appearance show the row under the pointer.

## v0.1.9

1. **Editing**: Edit a file in the pane beside the conversation and save with ⌘S; unsaved changes are never lost without asking, and git's changes are marked in the margin, each with a card to see or revert it.
2. **CSV**: Opens as a grid with lettered columns and numbered rows; edit a cell in place, or the file as written, where each column has its own color.
3. **Office Files**: Word, PowerPoint and Excel files open to read.
4. **Tabs**: Grouped by project into pills; drag a tab within its pill, or a pill by its folder mark.
5. **Home**: The greeting and the composer, with the folder to start in on a strip under it, and a plus on a project in the sidebar starts a session there on a tab of its own.
6. **Files Panel**: Copy and Paste on the menu, ⌘C and ⌘V on a row (to and from Finder too), ⌘Z to take a paste back, and a file's changes discarded from the Changes panel after a confirmation.
7. **Settings, Files**: Formatting R files on save (Air), on or off.
8. **Fixes**: A rename made while the agent works waits its turn, copying from the agent terminal reaches the clipboard, a session stays in the folder it started in, and Emaki no longer asks any terminal app for anything.

## v0.1.8

1. **File's Pane**: Click a file in the files panel to read it beside the conversation: code with line numbers and colors, markdown as it reads or as written, pictures, tables, and PDFs with search, selection, page previews and a table of contents; click again, or ⌘W, closes it.
2. **Writing**: The composer checks spelling and grammar as you type (English US or UK; Spanish, French and German spelling on a Mac) and capitalizes a new sentence; right-click a marked word for corrections, Learn Spelling or Ignore.
3. **Menus**: Every text field has Emaki's own right-click menu.
4. **Following**: The conversation follows new content when you are near the bottom, and a "New messages" button takes you to what arrived while you were reading higher up.
5. **Terminal**: One look for the shell terminal and the agent terminal, after Kaku, with a Terminal section in Settings; ⌘⇧T and ⌘⇧A show and hide them, and in the shell ⌘T opens a tab and ⌘W closes it.
6. **Pills and Code**: The model and effort pills open a list in place, and code blocks in a conversation are colored.
7. **Archive**: Sessions are copied as clones where the disk allows, and a session its agent deleted stays listed as archived.
8. **Look**: New icons (Tabler), the board is gone, Projects is now All Projects, and a folder inside a repository shows git's marks for its own files only.
9. **Fixes**: A question with previews reads correctly and can be answered, a session whose process is gone stops showing as working, and a stopped prompt is not sent twice.

## v0.1.7

1. **Terminal Panel**: A terminal inside Emaki at the conversation's right: shells in tabs, and the session's own agent as it runs; nothing opens a terminal app any more.
2. **Mouse and Keys**: Select with the mouse (copied on release), click and scroll in programs that take the mouse, and the line keys of a Mac terminal (⌘←, ⌘→, ⌘⌫, ⇧↩, ⌘K).
3. **Files Panel**: The project's folder as a tree with git's marks, a file's contents, what changed, and a switch of branch that carries your changes along or leaves them behind to restore later.
4. **Outline Panel**: A short label per prompt; click one to go there.
5. **Menus**: Right-click menus on sessions, tabs, files, the conversation, attachments and the branch name, a copy button on code blocks, and a right click on a word selects it.
6. **Composer**: Send with ⌘↩ or with ↩ (⇧↩ is always a new line), running subagents in a row over the composer, and "Type something" on a question card for your own answer.
7. **Tabs**: Hold ⌘ to see each tab's number.

## v0.1.6

1. **Hidden Terminal**: Sessions run in a terminal of Emaki's own; nothing done in Emaki touches a terminal of yours.
2. **Modes**: ⇧Tab or the mode pill changes the mode in place, and the model and effort pills show Claude Code's picker on a card.
3. **Composer**: Type `@` to pick a file or folder from the project, with a path that exists in the accent color, and a command left running in the background shows in a row over the composer.
4. **Sidebar**: Agents and Projects on cards, an edge to drag or double-click to fit, and the sidebar button and search beside the traffic lights.
5. **Tabs**: Switch instantly, share the row, drag to reorder, and answer to ⌘1 to ⌘9.
6. **Sessions**: Renaming a session renames it for Claude Code too, and every session keeps its own draft.
7. **Look**: Your own picture and name in Settings, Appearance, new icons (Phosphor), and scrollbars that fade after a second.

## v0.1.5

1. **Icon**: The scroll on cream, with a conversation on its sheet.
2. **Terminal Sessions**: A question or approval waiting in a terminal shows as a card in the window, the row under the conversation shows the terminal's own line in its colors, and a session started in Emaki shows in the terminal's resume list.
3. **Suggestions**: The prompt Claude Code suggests after a turn shows in the composer; → or Tab takes it.
4. **Modes**: Read from Claude Code and colored as it colors them, a change is one short line in the conversation, ⇧Tab steps a terminal session's mode, and the effort and model pills open the terminal's picker.
5. **Composer**: ⇧↑ and ⇧↓ select one line at a time, a paste scrolls to the caret, and Stop gives your message back only when Claude had not started on it.
6. **Fixes**: Durations read in whole seconds.

## v0.1.4

1. **Icon**: A handscroll on the terracotta plate.
2. **Home**: Recent folders as cards under a serif greeting; recents and the sessions page grouped by day, with a live row showing its state.
3. **Board**: Four open columns that reflow with the window and never scroll sideways.
4. **Settings**: Sections and segmented controls, and updates as one button.
5. **Composer**: Type "/" for the folder's slash commands; a command runs, a skill goes into the message.
6. **Questions**: Claude's questions show as cards, a session started in Emaki answers them from the window, and a terminal session takes you to the terminal and brings the window back when you are done.
7. **Turns**: Stop a turn from the window, with the message returned to the composer, and a message sent while Claude works shows at once, marked queued.
8. **Fixes**: `/compact` no longer leaves the board on "working", the context percentage uses the right window size, and softer shadows, pages that fade in, less work while idle.

## v0.1.3

1. **Top Strip**: The terminal, project folder and transcript buttons sit together at the top right, and the session's folder path is under the tabs in place of the stats.
2. **Look**: The app's icon and name in the sidebar, inline code in the accent color on a tinted plate, code in SF Mono (or Anthropic Mono from `~/.emaki/fonts`), and a tool card naming its tool once.
3. **Conversation**: A copy button and the time under a prompt or reply on hover.

## v0.1.2

1. **Status Line**: The script ships with the app and feeds the limits row; `emaki-core statusline restore` puts the old setting back.
2. **Open in Terminal**: Continue a session with `claude --resume` in a terminal window.
3. **Conversation**: Opens at its end and follows the reply as it streams, with text as the Claude app sets it and Claude's own mark turning while it works.
4. **Notices**: Shown under the composer, not in the sidebar.
5. **Fixes**: Bold drew as regular, scroll momentum crossed panels, and arrow keys stopped short of the composer's ends.

## v0.1.1

1. **Standalone**: The app stands alone; the Python command-line tool and web daemon are gone, and there are no hooks (delete any `emaki-hook` entries left in `~/.claude/settings.json`).
2. **Updates**: Emaki updates itself, from Settings or a daily check.
3. **Explain**: One plain sentence on what an opaque tool call does, on tool and permission cards.
4. **Limits**: Context and rate limits under the composer.
5. **Fixes**: Long tool output scrolls inside its card, pasted pictures show their names, a crash on some Codex sessions, and ⌘↩ leaving a line break.

## v0.1.0

The first release: every coding-agent session on your machine, read, searched and continued in one window.

1. **Kept for Good**: Every Claude Code and Codex session archived byte for byte, staying after Claude Code deletes it.
2. **Board**: Live sessions by state: needs you, planning, working, your turn.
3. **Search**: Full text across every session (⌘K), and find inside one (⌘F).
4. **Conversation**: Laid out like the Claude app, with a reply from the window, attachments, permission cards, and mode, model and effort pills.
5. **Markdown**: Every session also renders to a markdown file.
6. **Settings**: Appearance, accent, font and text size.
7. **Install**: On macOS drag Emaki to Applications (signed and notarized); on Windows SmartScreen asks once; on Linux run the AppImage or install the `.deb`.
