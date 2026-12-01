# Probing

How to look at a state of the window from a script, without the person's hands. Read this before checking a change to the app by eye.

## Rules

- Probe with a second copy, never the running app: `EMAKI_HOME` at a scratch directory. The agent's session is a child of the running Emaki (its hidden terminal), so quitting that Emaki ends the session.
- Never `pkill` by hand from inside the app. `scripts/relaunch.sh` is the only way the running copy is replaced.
- One scratch copy at a time, and each is seen gone before the next is started: a run's last step is `quit`, and the script that started it waits until no process with its `EMAKI_HOME` is left (`ps eww` shows a process's variables), and only then ends. A copy that did not quit stays in the Dock, and a morning of runs left eight there.
- `quit` asks before it quits when a file has changes not saved, as the window does, and the copy stays open on that question. A run that types in a file ends with `quit;file:ask:discard`. A copy ended by force with such changes leaves them as a draft in its scratch home, which the next run opens on.
- Put every stopwatch in before the first run, and compare before and after in as few runs as that takes. Each launch is a window on the person's screen.
- Say what was checked and what was not. A synthetic click does not reach a click handler in a background window, so "the click works" is not shown by a screenshot of the state the click leads to.
- A probe never makes the system ask the person for anything. macOS keeps one grant a bundle identifier (Documents, Desktop, Downloads), tied to the signature that asked: a copy of an app re-signed under the same identifier takes the grant from the app, and each then asks again whenever the other was allowed last, and git in the window fails with "Operation not permitted" until it is answered. So a probe runs the bundle `scripts/dev-app.sh` makes, or the installed app, as they are signed; a copy of a bundle is never re-signed under its identifier; and a probe that compares builds or runs one of its own reads only folders the system does not guard (a scratch project under `/private/tmp`, not under `~/Documents`), with a bundle identifier of its own.

## A second copy

- `EMAKI_HOME=<scratch>/home` gives the copy its own state. It still reads the real `~/.claude`, so real sessions can be opened.
- `CLAUDE_CONFIG_DIR=<scratch>/cc` with one hand-written transcript under `projects/<mangled-cwd>/<id>.jsonl` makes the copy archive and index only that, so a state can be drawn without touching a real session. A copy run this way has a Claude Code that is not logged in.
- A copy run with `EMAKI_HOME` leaves Claude Code's settings alone (it would otherwise point the status line at the scratch tree).
- What the window remembers is `<home>/state/ui.json`. Edit it before the launch to choose tabs or the sidebar. The files panel shows as its `files_open` says; every tab starts with its other panels closed and the rendered layout: open them with steps (`files`, `outline`, `term:shell`, `layout:cli`).
- `EMAKI_GO` step `press:<keystroke>` (`press:shift-up`) presses a key as the keyboard does, through every listener and binding on the way. The `EMAKI_KEYS` names send an action to the focus instead, which finds nothing wrong when a key never becomes its action; `EMAKI_KEYS` takes `press:<keystroke>` too, with the composer focused first. `treecaret` prints the selection in the tree's name field.
- `EMAKI_GO` step `attach:<path>` puts that file in the composer, as a drop does; `attach:<path>,<path>` drops several at once, in that order.
- `EMAKI_GO` step `termput:<text>` types into the terminal showing without Return (`termtype:` adds one), and `termcursor` prints the cursor, its row, the screen's place and its cell size, for a `clickat:` on a cell; `term:sel:<unit>,<line>,<col>,<line>,<col>` selects, and a selection of one letter by the letter is empty, as a press that never moved is.
- `EMAKI_GO` step `winshot:<path>` writes a picture of the window as it is then, the run going on, so several states are looked at in one launch.
- `EMAKI_GO` step `reopen` closes the main window and opens it again, as a Dock click does after the last window was closed. The window opened runs none of the steps; `EMAKI_SHOT` takes it.
- `EMAKI_GO` step `updatefound:<version>` says a newer version waits, as a check finding one does, and starts nothing: the gear's and About's dots. `update:<version>` begins an update as the settings' button does, whether or not the release is newer. On Windows `EMAKI_UPDATE_FEED` names the folder or address Velopack reads its feed from in place of the latest release, so an update can be tried with packages of one's own.
- `EMAKI_GO` step `size:<small|medium|large|custom>` picks Text, Size's preset; `textsize:<place>:<points>` sets one place's size (conversation, composer, preview, editor, terminal).
- `EMAKI_GO` step `pointer:<x>:<y>` moves the pointer there, in points from the window's top left, through the window as the mouse does, so a hover and its tooltip can be drawn; `wheel:<x>:<y>:<dy>` scrolls that many points there; `composercaret` prints what the composer holds and its selection; `wheelx:<x>:<y>:<dx>` is a sideways stroke (less than none shows what lies to the right); `clickat:<x>:<y>` presses and lets go there as well, `rightat:<x>:<y>` the same with the right button. `dragat:<x>:<y>:<x2>:<y2>` presses at the first place, moves to the second with the button down and lets go there, `holdat:` the same without letting go (a terminal's selection held past its edge) and `letgo:<x>:<y>` lets go there, and `seltext` prints what the window has selected. `fontlist:<chat|cjk|mono>` opens Settings, Text's list of the system's faces for that place (the settings window open first, `EMAKI_SETTINGS=text`), `fonttype:<words>` types in its search (`_` for a space) `fontpick` chooses the face ↑ and ↓ are on, and `fontclear:<place>` presses that custom tile's ×. `shortcut:<id>` opens Settings, Shortcuts with that command's tile waiting for keys, and `shortcutkey:<keystroke>` presses one in the settings window as the keyboard does.
- A new home copies the whole archive (over a gigabyte here) and reads every session before the ones after the newest can be opened. Keep one scratch home for a run of probes and write its `ui.json` again before each, and remove it when done.
- A probe variable whose value holds a space is not handed to the copy (`scripts/dev-app.sh` passes only those without one), so every step after it is lost without a word: `say:hello`, not `say:hello there`.
- `EMAKI_GO` step `termstate` prints whether the terminal card is up, whether by itself, what the registry says and the top of the hidden terminal's screen. In the comparison of changes, `changeclick:<path>` is a click on a file (`changeclick:cmd:<path>`, `changeclick:shift:<path>` with that key), `changeband:<y>:<y2>` a rectangle dragged down the list and `changeband` its release, `changeoff` a click on the list's empty room, `changesw:<w>` a drag of the divider beside the files (`historyw:<w>` and `historyfit` the same of the divider beside a commit's files in the history), `changesfit` a double click on it, `changemenu:<path>` a right click, and `changesel` prints the files chosen and the one shown.
- In the sidebar, `smark:<id>` is ⌘ and a click on a session and `smarkto:<id>` ⇧ and one (the id's start; a session the sidebar does not draw is no end of a range), `sidemenu:<project>` and `sidemenu:session:<id>` are right clicks, `sideask:archive` and `sideask:delete` ask it of what is chosen (nothing answers), and `sidesel` prints what is chosen. `sideband:<y>` counts from the first project's row, not from the card's heading.
- The Trash is drawn from `<home>/state/trash.json`: write `{"claude-code:<id>": {"at": <unix seconds>}}` before the launch to have sessions in it without deleting any (the question is not answered from a script). An `at` thirty days back is removed for good by the copy at launch. A copy without `CODEX_HOME` reads the real Codex sessions: point it at an empty folder when anything is deleted.
- A folder Claude Code asks about trusting is a new git repository beside others (not one under `/tmp`, nor an empty folder). Nothing answers the question from a script.
- A copy run with `EMAKI_GO` keeps its window over every other app's (`sys::keep_on_top`): under the window in use it draws nothing, opens no session and runs no step, and the system no longer lets a copy step in front of the app in use.
- An outline over a real session asks a model for its labels, on the person's account. A tab starts with it closed; open it on a real session only when the outline is what is being looked at.

## Launches

```
cargo build -p emaki-app && ./target/debug/Emaki
cargo test -p emaki-core
EMAKI_OPEN=<session-id prefix> ./target/debug/Emaki    # open a session on launch
EMAKI_PAGE=new|sessions|agents ./target/debug/Emaki     # land on a page
EMAKI_FIND=<text> ./target/debug/Emaki                 # open the find bar on that query
EMAKI_SETTINGS=1 ./target/debug/Emaki                  # open the settings window (=about: on that section)
EMAKI_GO=x EMAKI_SETTINGS_SHOTS=<folder> ./target/debug/Emaki  # every section of the settings window, light then dark, a picture each in that folder, then quit
EMAKI_GO="x;unarchive:<id>" EMAKI_OPEN=<id> ./target/debug/Emaki  # Unarchive Session from that session's menu, as the sidebar does it (it asks nothing; Archive and Delete ask, and no step answers)
EMAKI_GO="x;lightbox:<picture>" EMAKI_OPEN=<id> ./target/debug/Emaki  # that picture shown large, as a click on an attachment shows it; press:cmd-k opens the search palette
EMAKI_GO="x;pics:0;press:right;pics" EMAKI_OPEN=<id> ./target/debug/Emaki  # the lightbox on the first picture of the last prompt with several, as a click opens it; the arrows step, and pics prints which it shows
EMAKI_TYPE=/co ./target/debug/Emaki                    # put that text in the composer
EMAKI_QUESTION=1 EMAKI_OPEN=<id> ./target/debug/Emaki  # hold a sample question on that session
EMAKI_GO=terminal EMAKI_OPEN=<id> ./target/debug/Emaki  # press "go to the terminal" on it
EMAKI_GO=type:/status EMAKI_OPEN=<id> ./target/debug/Emaki  # type that into its terminal and send
EMAKI_GO=pill:effort EMAKI_OPEN=<id> ./target/debug/Emaki  # click a pill: pill:mode, pill:model, pill:effort; step:mode is ⇧Tab
EMAKI_GO="step:mode;button:terminal" EMAKI_OPEN=<id> ./target/debug/Emaki  # several steps, five seconds apart; button:terminal is the top-right button
EMAKI_GO=effort:high EMAKI_OPEN=<id> ./target/debug/Emaki  # send a value without the picker: effort:, model:, mode:
EMAKI_GO="page:new;newfolder:<path>;newagent:codex;say:<words>" EMAKI_OPEN=<id> ./target/debug/Emaki  # a new Codex session: the folder, the agent, a message (a real model call); allow, deny and stop answer the oldest card and stop the turn; pick:mode and pick:agent open those lists
EMAKI_GO="open:<id2>;page:new" EMAKI_OPEN=<id> ./target/debug/Emaki  # go to another session, or to the new-session page
EMAKI_GO="page:new;pick:folder" EMAKI_OPEN=<id> ./target/debug/Emaki  # the new-session page's list of folders (steps wait for a session to be open, so name one)
EMAKI_GO="page:new;pick:folder;remotefolder:dev:<remote computer>" EMAKI_OPEN=<id> ./target/debug/Emaki  # walk a remote computer's folders in that list: remotefolder:in:<path>, up, back, use:<path>; remotefailed says Connection failed at Connect's left in Settings, Remote control; sideplace:<local|id|+add> opens a computer in the sidebar's card (+add presses Connect a Device…, with none saved, which opens Settings on Connected Devices); settings:remote opens Settings on Connected Devices and remoteremove:<id> presses that computer's bin there, which asks, and remotegone:<id> removes it as Remove does (it is forgotten in the copy's home); remoteway:<id>:<n>:on presses the nth way's Connect and remoteway:<id>:<n>:x its cross, remotename:<id> writes that computer's name in place as a double click does (shortcutkey: types in it); remotesign:<id> presses Claude Code's mark on that computer and remotesign:<id>:codex Codex's (the page, and Codex's code, are printed to the log, never opened or copied), remotecancel presses the sign-in's cancel, remotecode:<code> types the code and signs in, and settingsshot:<path> writes a picture of the settings window as it is
EMAKI_GO=folder:<name> EMAKI_OPEN=<id> ./target/debug/Emaki  # click that folder in the sidebar; mark:<name> is ⌘ and a click on it and markto:<name> ⇧ and one, projects:open, projects:hide and projects:show what the menu of those chosen does, hidden a press on Hidden at the Projects card's foot, temporary one on Temporary, archived one on Archived and trash one on the Trash, collapseall Collapse All Projects on the card's band, and sideband:<y>:<y2> a rectangle dragged down the Projects card; project:<name> is a click on a project on the sessions page and pagesection:<0-3> one on a section's heading there (Projects, Archived, Temporary, Trash); manage is its Select button, pickrow:<id> and pickproj:<project> are a click on a row while choosing, with `+` before the name for ⇧ (`pickrow:+<id>`), picked prints what is chosen, pickall:<project> chooses a project's sessions, manage:archive and manage:delete ask (and nothing answers)
EMAKI_GO="sidebar" EMAKI_OPEN=<id> ./target/debug/Emaki  # the sidebar's button: folds it to the rail, or opens it from there
EMAKI_GO="pin:<project>;pin:<other>;pindrag:<other>:<project>" EMAKI_OPEN=<id> ./target/debug/Emaki  # pin two projects (pin: again unpins), then drag the second onto the first
EMAKI_GO="open:<id2>;tabhints" EMAKI_OPEN=<id> ./target/debug/Emaki  # the tabs' numbers, as holding ⌘ shows them
EMAKI_GO="x;tabdrag:<id2>:0;pilldrag:<folder>:500" EMAKI_OPEN=<id> ./target/debug/Emaki  # drag a tab along its pill, or a folder's pill along the row, to an x from the row's left edge
EMAKI_GO="x;tree:crates;file:README.md" EMAKI_OPEN=<id> ./target/debug/Emaki  # the files panel: open a folder, show a file (file:off closes its pane, file:raw and file:read choose how markdown or a table shows; file:fold:<line> folds the section that line heads, file:type:<words> puts words at the start of the editor and file:save saves it; file:peek:<n> opens the nth change against git on its card and file:revert reverts it; with changes not saved, file:off or quit brings the question up and file:ask:save, file:ask:discard or file:ask:cancel answers it; in a PDF pdf:all selects everything, pdf:sel:<from>,<to> those glyphs, pdf:text prints the selection, pdf:find:<words> finds and pdf:next steps, pdf:pages and pdf:contents are the two buttons, pdf:page:<n> goes to a page; in a Word document word:type:<words> types, word:compose:<words> is an input method still composing, word:run:<id> runs one of the engine's commands, word:style:<name> gives the paragraph a style, word:all selects everything and word:style opens the list of styles; file:menu is a right click in the pane; file:spell prints the marks on a file of prose, file:spellmenu opens the first mark's menu and file:spellfix takes its first correction); filemenu:<path> is its right click; files is the files panel's button and outline the outline's seam; outline:<n> goes to that round; panelw:<w> drags the files panel's edge, panelfit is the double click on it; layout:cli and layout:rendered choose the layout as its seam does; commitsay:<words> writes the commit's summary and commitgo presses Commit; branches opens the list of branches, branchq:<words> types in its field, branchask:<name> shows the question a switch asks, branchgo:<name>:leave|bring answers it, branchrestore puts left changes back; branchmenu:<name> is a right click on a branch, branchdel:<name> the question Delete asks (branchdel:<name>:remote with its tick on) and branchdelgo its Delete; changes opens the comparison and changes:off closes it; in a folder of checkouts repolist opens the list of them and repo:<name> chooses one
EMAKI_GO="page:sessions;sessions:<folder>" EMAKI_OPEN=<id> ./target/debug/Emaki  # the sessions page, then a project opened on it and the page brought to it
EMAKI_GO="side:320;sidefit" EMAKI_OPEN=<id> ./target/debug/Emaki  # drag the sidebar's edge to that x; then the double click on it
EMAKI_GO="x;scroll:-3000;x;unread" EMAKI_OPEN=<id> ./target/debug/Emaki  # scroll the conversation by points (less than none is up), then click "New messages"; append rows to a scratch transcript meanwhile to have something new
EMAKI_GO="x;term:shell;term:w:300;winw:800" EMAKI_OPEN=<id> ./target/debug/Emaki  # term:w:<w> drags the terminal panel's edge to that width; winw makes the window that wide, as a drag of its edge would: here with the files and a terminal both showing, to see which is put away
EMAKI_GO="x;term:shell;termfocus;panes;winw:970;panes" EMAKI_OPEN=<id> ./target/debug/Emaki  # panes prints the window's width, whether the sidebar, the panel at the left and the terminal panel show, and where the keyboard is; termfocus puts the keyboard in the terminal, as a click on it does
EMAKI_GO=gitlicense EMAKI_OPEN=<id> ./target/debug/Emaki  # the Files panel's strip as a Mac with the Xcode license not agreed to has it (the panel must be open: `files_open` in ui.json)
EMAKI_GO=shells EMAKI_OPEN=<id> ./target/debug/Emaki  # open the card of commands running in the background; agents is the subagents' card
EMAKI_GO=menu EMAKI_OPEN=<id> ./target/debug/Emaki  # the session's right-click menu; renaming shows the rename field, name:<words> names it
EMAKI_GO=dialog:2 EMAKI_OPEN=<id> ./target/debug/Emaki  # press that in the terminal's dialog (a digit, or tab); answer:<words> types an answer, goto:<n> goes to that tab
EMAKI_KEYS=down,down,tab EMAKI_TYPE=/mod ./target/debug/Emaki  # press the slash list's keys (up, down, tab, esc)
EMAKI_KEYS=rename,up,caret EMAKI_OPEN=<id> ./target/debug/Emaki  # open the rename field on that session, press keys in it, print where the caret is
EMAKI_KEYS="type:see @cr,down,tab,text" EMAKI_OPEN=<id> ./target/debug/Emaki  # type into that session's composer (no commas), press the list's keys, print what it holds
EMAKI_GO=send:hello EMAKI_OPEN=<id> ./target/debug/Emaki  # send that message once the session is open (or with EMAKI_PAGE=new, start one)
EMAKI_TERM_KEYS=left,s EMAKI_GO=pill:effort EMAKI_OPEN=<id> ./target/debug/Emaki  # press keys on the terminal card (left, right, up, down, enter, esc, tab, or a letter)
EMAKI_SHOT=/tmp/shot.png EMAKI_OPEN=<id> ./target/debug/Emaki  # write a picture of the window there after EMAKI_SHOT_AFTER seconds (5) and quit
```

`EMAKI_GO` step `choose:<label>` clicks that choice on a driver's question card and `reply:<words>` types those words as its answer; `askterm` is Show the terminal on what only the agent's terminal can take. `EMAKI_CODEX_CONFIG=<key=value>;<key=value>` hands Codex's app server config of the probe's own with `-c`, with `~/.codex/config.toml` left as it is: an MCP server to ask with, as `mcp_servers.<name>.command=…;mcp_servers.<name>.args=[…]`.

`EMAKI_GO` steps run five seconds apart, separated by ";". `EMAKI_SHOT` writes the picture after `EMAKI_SHOT_AFTER` seconds (5) and quits, so set that past the last step. The picture is taken from inside (`sys::shoot_window`): a process may capture its own window without Screen Recording access, which the terminal running the probe often lacks. Crop a capture with PIL to read a detail.

`EMAKI_KEYS` names `up`, `down`, `tab`, `esc` and `back` are pressed as the keys themselves, through the bindings of whatever has the keyboard: the composer's editor and a toolkit field name their actions apart. `EMAKI_KEYS=send` is ⌘↩, `blur` takes the focus off everything, and `astray` puts it on an element no frame holds, as a thing closed leaves it (`EMAKI_FOCUS_DEBUG=1` prints where it is at every draw, and whether the native keyboard is at the window's own view; `EMAKI_GO=web:keys` gives it to the page in the web view as a click there does, and `EMAKI_KEYS_STAY=1` stops the window taking it back): `EMAKI_KEYS=tabs,blur,closetab,tabs` shows what ⌘W does then.

`EMAKI_GO` step `file:caret:<byte>` puts the caret in the file's editor there and `file:dump` prints its text and selection, so a key pressed in it (`press:`) can be read back. `press:cmd-k+cmd-u` presses keys one after another in one step, as a chord's are: steps are five seconds apart and gpui waits about a second for a chord's next key.

A markdown file written in as it reads: `clickat:` puts the caret, `holdat:` drags, `doc:type:<words>` types as the keyboard does (`_` for a space, `\n` for a line end), `press:` presses keys, and `doc:dump` prints what the editor holds, its selection, whether it has the keyboard, and the file's editor's text. `EMAKI_PIECE_DEBUG=1` prints each piece's height as it is measured.

`EMAKI_GO` steps `treeall` (⌘A in the files tree) and `treeband:<y>:<y2>` (a rectangle dragged down it, in points from the tree's top); `file:menu` with the editor showing is a right click on its first line's word.

`EMAKI_GO` step `warn:<title>|<rest>` puts a warning under the prompt as if Claude Code had (`_` for a space), and `warn:` with nothing takes it away: the tray's warning line.

`EMAKI_LANG=<code>` (`zh-Hans`, `zh-Hant`, `ja`, `ko`, `fr`, `de`, `es`, `en`) draws the window in that language whatever is chosen, and changes nothing that is saved. `EMAKI_SETTINGS_SHOTS` with it shoots every section in that language.

`EMAKI_NO_AGENTS=1` shows the new-session page as a machine with no agent on it has it.

Debug prints: `ZED_MEASUREMENTS=1` (gpui's own: each frame's duration, which counts the wait for the display, so a process's CPU time over a stretch, `ps -o cputime`, is the measure of what a state costs), `EMAKI_TIMING=1` (load and hand-over per open), `EMAKI_A11Y=1` (gpui's view of the accessibility tree at every draw), `EMAKI_SCROLL_DEBUG=1` (every wheel event with its phase and owner), `EMAKI_GLIDE_DEBUG=1` (the outline's move and the move to the new messages, tick by tick), `EMAKI_OUTLINE_DEBUG=1`, `EMAKI_PTY_LOG=<file>` (the hidden terminal's raw output).

A variable that steers one launch (`EMAKI_PAGE`, `EMAKI_GO`, `EMAKI_SHOT` and the rest above) is not handed to the agent's child (`driver::child_env`). Set on a relaunch, one used to reach the session's shell and every relaunch from there, so the window opened on the same page from then on.

## The core from a terminal

`emaki-core` has a subcommand for most of what the window does, and none needs a window: `list`, `render`, `build`, `archive`, `sync`, `search`, `bench`, `shells`, `outline` (`--summarize` labels every round and `--overview [n]` makes the overview, the first n rounds and then the rest as an update does; both make real model calls), `git`, `files`, `peers`, `inbox`, `options`, `explain`, `update`, `statusline`, `drive`, `pty`, `screen < text` (what a terminal screen holds).

## What a synthetic event reaches

- A `mouseMoved` `CGEvent` sent with `postToPid` moves gpui's hover without moving the real pointer, so a hover state is one event and a capture away.
- Mouse-down and mouse-up sent the same way do not reach a click handler in a background window. Check a click's effect through `EMAKI_GO`, or with a probe build that changes the state on a timer.
- A synthetic key does not reach a background window either; `EMAKI_KEYS` and `EMAKI_TERM_KEYS` dispatch the actions through the focus instead.
- When keys are sent for real, send key codes (System Events `key code`, or a `CGEvent` with the right virtual key). A unicode string on virtual key 0 reaches the composer but not a single-line input.
- A synthetic `CGEvent` scroll carries `CGScrollPhase` values (began 1, changed 2, ended 4) and `CGMomentumScrollPhase` (begin 1, continue 2, end 3), not the `NSEventPhase` bits gpui reads.
- A terminal without Accessibility access cannot press ⌘F or ⌘, in the window, which is why `EMAKI_FIND` and `EMAKI_SETTINGS` exist.

## Environment traps

- `open` hands a newly launched terminal app the opener's environment, so a probe copy run with `CLAUDE_CONFIG_DIR` at a scratch tree starts a terminal whose Claude Code is not logged in. Have the terminal app running first.
- `kaku cli spawn` hands the new pane the caller's environment, so a session started from inside a Claude Code session is its child and never registers. Start it from a script that unsets `CLAUDE*` first.
- A terminal that says "Transcript saving is off, inherited CLAUDE_CODE_CHILD_SESSION marker" was launched by an Emaki started from inside a Claude Code session, and carries that session's variables. Quit the terminal app and reopen it. An agent that starts Emaki clears every `CLAUDE*` variable first.
- `emaki-core pty --resume <id>` can stand in for the person's terminal.
- In a Windows or Linux VM, an app started by the VM tool's command runner lives in that command's job: it is ended with the command, and on Windows everything it starts ignores Ctrl+C, so a terminal there cannot interrupt a program. Start the app the person's way, through Explorer (`explorer.exe <path>`) or the desktop's app search, to look at either. A variable for it is set with `setx` before Explorer starts it. `EMAKI_GO` steps run once a session is open, so a VM with no session runs none.

Each feature's own probing notes are at the end of its doc.
