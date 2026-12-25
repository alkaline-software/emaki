# Emaki beside another app

Emaki's conversation as a part of a window of another of the studio's apps. Onyx is the first (its `docs/emaki.md`). About `crates/emaki-app/src/beside.rs`, `beside/pane.rs`, `beside/platform.rs`, `sys::beside`, and what `beside::on()` changes in the window.

**The host has no Emaki in it.** It finds the person's own Emaki, starts a copy of it, and says how much room it has, which folder it is for, and the look. Everything drawn and done in the panel is that Emaki's, so a host that never changes shows whatever the Emaki on the computer has become. That holds only while the words between the two stay few and stay understood.

**There is no window.** The panel is a window to gpui and nothing to the Mac. Each frame is drawn into a surface of graphics memory the two apps share, and the host paints it in its own window among everything else there; what the pointer and the keyboard do in that place comes back as words. The first build was a window of Emaki's kept over the host's. It blinked as the host came forward, was left out of a picture of the host's window, went blank under a double click, and had nothing of the host's drawn over it.

## Rules

- **A word once said is always understood.** Hosts stay as they are for years. A word of the protocol is never renamed, never given another meaning, and never made one a host must say; a new one is added, and a host that does not know it passes it over, as `beside::read` passes over what it does not know. `SPEAKS`, and the bundle's `EmakiBeside`, go up only when a host must be told it is too old, which is to be avoided.
- **A panel is for one folder** (`beside::folder`). The index is cut to the folder's sessions as it comes in (`HubEvent::Index`), and every list, count, tab and search goes by what is left. What goes to another project, to the settings or to the agents' page does nothing in a panel (`picker_open`, `open_search`, `side_place_go`, `open_settings`, `show_agents`). A new way between projects is closed there too.
- **What the host says is done between gpui's updates** (`heard`, `pane.rs`). gpui is asked for an update in turn by each of them, and hears nothing while it is in the middle of one.
- **Every Info.plist has `EmakiBeside`**: the release's (`crates/emaki-app/macos/Info.plist`), `make-app.sh`'s and `dev-app.sh`'s. A host reads it before it starts anything, and takes an Emaki without it for one too old.
- **The panel remembers apart** (`ui_state::file`): `state/beside-<host>-<folder>.json`, never `ui.json`, since it runs beside the person's own Emaki. What both share (the archive, the index, the settings) is written as two Emakis open at once always have.

## How a host starts it

The host listens at a Unix socket in a folder of the person's alone, and runs the bundle's own executable, `Emaki.app/Contents/MacOS/Emaki --beside <socket>`, with the environment the Dock gives (`HOME`, `USER`, `SHELL`, `TMPDIR` and the like, no `SHLVL`, so Emaki asks the person's shell for their PATH). The process starts itself again in its own place before anything else (`sys::beside::own`): no longer in the host's name, so what the system lets it read is what Emaki was allowed, and as an app with no Dock icon. Opened through the system instead (`open -n`), its icon came to the Dock for a moment at each start.

Then each side writes lines, each one JSON object. The host's first is `hello`. When the socket closes, the panel's Emaki quits as at any quit. Places and sizes are in points, from the panel's top left.

| The host says | |
|---|---|
| `{"hello": {"app", "folder", "look", "opens"}}` | its short name, the folder, `light` or `dark`, and the extensions of the files it shows itself |
| `{"room": {"w", "h", "scale"}}` | how large the place is, and how many pixels a point has |
| `{"show": true}` | whether it is to be seen: nothing is drawn while it is not |
| `{"focus": true}` | whether the keyboard is in it |
| `{"folder": "/path"}`, `{"look": "dark"}` | another folder, another look |
| `{"mouse": {"does", "x", "y", "button", "clicks", "mods"}}` | `move`, `down`, `up`, or `out` as it leaves; with a button held it may be outside |
| `{"wheel": {"x", "y", "dx", "dy", "lines", "phase", "mods"}}` | by points, or by lines; `began`, `moved` or `ended` |
| `{"key": {"key", "types", "held"}}`, `{"key_up": {"key"}}` | `cmd-shift-t`, and the character it types where it types one |
| `{"mods": "shift-cmd"}` | the modifiers held, as they change |
| `{"text": "words"}` | words from an input method, put in as they are |
| `{"mark": {"text", "from", "to"}}`, `{"unmark": true}` | words still being composed, what of them is chosen in UTF-16, and the composing left as it stands |
| `{"files": {"does", "x", "y", "paths"}}` | files held over it (`over`), let go in it (`drop`), taken away (`out`) |
| `{"chosen": ["/path"]}` | the files chosen, after `choose` |

| Emaki says | |
|---|---|
| `{"ready": {"version", "speaks"}}` | the folder's page is drawn: the frames from here on are to be shown |
| `{"frame": {"surface", "scale"}}` | a frame: its surface's number |
| `{"cursor": "text"}` | the pointer's shape, by CSS's name |
| `{"caret": {"typing", "x", "y", "w", "h"}}` | whether what has the keyboard takes words, and where its caret is, for the input method's choices |
| `{"focus": true}` | it asks for the keyboard |
| `{"open": "/path"}` | a link to a file of the folder's, of a kind the host opens |
| `{"choose": "files"}` | the system's panel for choosing files is to come up over the host's window |
| `{"away": true}` | ⌘W with nothing left to close: the host puts the place away |

## The frames

`platform::Beside` is the Mac's platform with one thing of its own: the first window opened is a `Pane`. `clock` ticks the main thread as the display is due a frame, and gpui draws when something changed, as in any window. The frame goes into the surface least lately used of four (`free_surface`) that nobody holds: `IOSurfaceIsInUse` counts across apps, so a host that holds the frame it shows keeps it from being drawn in again. It is said once the graphics processor has drawn it. A surface is made findable by its number from another process (`IOSurfaceIsGlobal`), which any program of the person's could do too, as it could read the transcripts.

gpui's renderer draws into a layer of a window's or, for tests, an image in memory. The studio's copy has a third way, into a texture given (`render_to_texture`, `vendor/gpui/UPSTREAM.md`).

## The keyboard

A key is gpui's first and a character typed where nothing took it (`pane::key`), as AppKit does it. The host decides which keys are its own. One that types a character goes through the system's input method on the host's side, and comes as a `key` when it typed just that, else as `text`.

`keep_focus` gives the keyboard to the window wherever what has it is not drawn, so the composer is given it a frame after the conversation is first drawn (`beside_keys`).

## What differs in the page

`Workbench` is the same one. In a panel it has no frame round its card (`workbench::frame`), no rail, no sidebar and no traffic lights. It has no path bar under the tabs, no folder on the strip under a new session's composer (`folder_tray`), since the host shows the folder already, and no outline (`outline_drawn`). Its tabs are all one folder's, so they stand in the row with no track around them and no folder to move them by (`render_tabs`, `pill_lead`). At the strip's left stands one button, the home's. The files panel and the shell have their buttons only where there is room for them. The strip drags nothing. It looks for no update: the person's own Emaki does. The folder is gone to once the index is in (`beside_sync`): the tab last shown, else a new session. A file's link goes to the host when it is the host's to open (`beside::open`), else to the pane where that fits, else to the system.

Not there yet: VoiceOver hears nothing of the panel, since what it reads of a window is AppKit's.

## The home

A session begun with nothing sent is the panel's home (`workbench/folder_home.rs`): the folder's sessions stand where its conversation will, over the composer, so going to another session and beginning a new one are one page. The strip's plus, ⌘T and what went to the sessions page all come to it (`folder_home`, `show_sessions_in`), and so does the last tab closed. There is one empty session a folder, so there is one home. Its own tab closed with no other left puts the panel away.

A session opened from it takes its tab (`folder_home_open`), so looking through the list leaves no empty tabs. With words typed in the composer the home keeps its tab and them.

A press on a row's mark chooses it, as ⌘ and a press anywhere on the row does, and ⇧ takes the rows between. What is chosen, asked and said is the sidebar's, which a panel does not draw: `side_sessions`, `side_session_menu`, `manage_ask_of`. The bar over the composer has Archive and Delete for them, with their words where those fit. Archived and Trash are lines at the list's foot that open in place, there while they hold something.

## Another app as a host

Onyx's `emaki.rs` and the end of its `sys.rs` are the whole of a host: finding Emaki and reading `EmakiBeside`, the states without it (not installed, too old, did not open), the socket, the frames, the pointer and the keys. It needs gpui's renderer to paint a surface of one plane, blue first, which upstream's does not: the studio's copy has the change (`vendor/gpui/UPSTREAM.md`).

## Looking at it

A host started with `EMAKI_HOME`, `CLAUDE_CONFIG_DIR` and `CODEX_HOME` at scratch folders hands them on, and `EMAKI_GO` with them. `scripts/dev-app.sh --bundle` makes the bundle a host starts, with nothing opened. `EMAKI_SHOT` takes nothing of a panel, which has no window: the picture is the host's. Only the Mac has the panel; elsewhere `--beside` says so and ends.
