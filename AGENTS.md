# AGENTS.md

## What this is

**Emaki** is a desktop app (Rust + GPUI, `crates/`) that keeps every coding-agent session on this machine byte for byte, renders each to markdown, searches all of them, and lets you continue a Claude Code or Codex session from the window. Nothing here enters a session's context window, and nothing ever writes to a transcript. It grew out of a Python CLI and web daemon, removed on 2026-09-29; git before that date has them.

## The one idea

**Copy first, render second.** Claude Code deletes transcripts after `cleanupPeriodDays` (default 30) with no warning. Every other tool in this space reads `~/.claude/projects` and stops there, so they all inherit that expiry. `archive::sweep` runs before anything else touches a session for exactly this reason: if rendering fails, the bytes are already safe.

Compaction is *not* a threat: it appends a boundary and keeps writing to the same file, leaving earlier rows intact. Verified against a real session that dropped 460k tokens from context and kept all 440 pre-boundary rows.

**The JSONL transcript is the source of truth.** Claude Code writes a complete record of every session to `~/.claude/projects/<mangled-cwd>/<session>.jsonl`. Emaki parses that; a file watcher and a rescan only say *when* to look.

**A session is four files, not one.** Missing any of them makes "fully reproducible" untrue::

    <project>/<session>.jsonl
    <project>/<session>/subagents/agent-*.jsonl
    <project>/<session>/subagents/agent-*.meta.json
    <project>/<session>/tool-results/<id>.txt

**The archive is a peer source, not a backup.** `index_sessions` unions live and archived transcripts, so a session Claude Code has deleted stays listed, searchable, renderable and exportable. It is flagged `archived` and shown as "archived", under its own agent.

Everything else follows:

- The model is a **pure function** of the transcript, so the markdown is **regenerable**. There is no append-only bookkeeping, no reserved call numbers, no supersede-by-appending-a-duplicate, no `flock` between writers. Writes are `tmp` + `os.replace`.
- Capture **does not depend on the app running**. Every launch backfills every session ever run.

The first version of this project (then called scribe) reconstructed conversations from Claude Code hook stdin instead, and its README conceded the result was "not a full audit trail". Do not reintroduce that. If you need something the model lacks, get it from the transcript.

## The standard

Emaki is an elegant app, held to the bar of the work that wins Awwwards, the Webbys and the FWA (`docs/design.md`; read it before changing anything a person sees): a considered layout, and motion wherever anything changes. Every change meets this unasked. The person has asked many times.

- **Nothing changes from one frame to the next.** What appears, goes, opens, closes, grows or moves does so over a moment, with what is around it: a card, a line, an arrow, a scroll a click starts, a row that takes another place in its list (pinned, let go, sorted). A jump is a bug, and every new action is checked for it before the reply. Use the pattern its neighbors use. (`docs/window.md`, Motion)
- **No pause at the end of a motion.** It runs into its place and stops, with no crawl, hesitation or second step in its last frames; every new animation so far had one until it was looked for. The causes and the fix are in `docs/window.md`, Motion.
- **What is cut says so:** it fades out at that edge and can be reached.
- **Nothing square stands in a round corner.** gpui cuts what a box holds at its box, not at its curve, so a fill, a fade, a ring or words that reach a rounded box's corner show square in it. Look at all four corners of anything round, scrolled and not. (`docs/design.md`, Rules)
- **A motion that repeats runs on the window's clock** (`ambient::phase`), never on `Animation::repeat`, which draws the whole window at the display's rate for as long as it runs. The conversation's list, the sidebar and a markdown file are views the window keeps between frames: what they are drawn from must reach them. (`docs/window.md`, Frames)
- **Words are few.** Say what to do once, to someone who can use a computer: no line on how to paste or type a password, and no note that repeats what the control above it already shows.
- **Look before saying it is done:** at all the change shows, hides or moves, and at the layout in a narrow window.
- **Intuition is the only standard.** What a person does in one place works the same in every place like it: what the composer does with a click, a drag past the edge, ⌥⌫, ⌘⌫, ⌘A and Backspace on a selection, the terminal does too, and so does every field, list and pane, now and later. Another app's way (Kaku's, iTerm's) is a reference, never the goal.
- **What looks wrong or feels awkward is a bug,** whatever the cause: another program's output, a convention, a platform's habit. Fix what the person sees, and do not answer with why it is so or that it is meant to be.

## Rules that hold everywhere

Each is here because breaking it loses data or reintroduces a bug that was already fixed once. The doc named after a rule has the full story.

- **Nothing writes to a transcript, and nothing enters a session's context.** A rename, a mode, a command: Claude Code makes the change, by its own command typed in its terminal. (`docs/window.md` on rename, `docs/channels.md`)
- **Copy first.** `archive::sweep` runs before anything renders, and the archive is never fed its own file as a source. (`docs/transcript-format.md`)
- **No hooks, ever.** A hook at a path that moved exits 2, and Claude Code reads exit 2 as "block every prompt". The one write to Claude Code's settings is the status line, whose script never exits non-zero. (`docs/core.md`)
- **One writer per transcript where we can choose.** Never start a second Claude Code on a running turn. (`docs/channels.md`)
- **Nothing is sent to, typed in or ended in a terminal of the person's, and no terminal app is asked anything.** The window uses its own hidden terminal: no `kaku cli`, no AppleScript, no System Events keys. (`docs/channels.md`)
- **Never `--bare` on a `claude` child** (it skips the keychain and breaks subscription users), and strip every `CLAUDE*` variable but `CLAUDE_CONFIG_DIR` from a child's environment. (`docs/channels.md`)
- **Never assert `from-mode` on an inbox message.** (`docs/transcript-format.md`)
- **Never press ⇧Tab a counted number of times to reach a mode.** One of the modes on the way can be bypass. One press for one press. (`docs/modes.md`)
- **Waiting on the terminal is waiting on a state, never a length of time.** The registry's status and what is on the screen say when. (`docs/channels.md`, `docs/modes.md`)
- **Whatever an agent asks is shown.** A question with a card of its own gets the card; anything else the hidden terminal stops on is drawn as it is, on the terminal card. A new kind of question is never a reason for the window to wait in silence. (`docs/channels.md`, The terminal card)
- **Never splice a list item the reader may be inside.** gpui moves the scroll anchor to the start of the spliced range. (`docs/conversation.md`)
- **A click the window swallows goes through `swallow_click`,** or the toolkit's text drag never ends. (`docs/window.md`)
- **Every input the window owns sits in a focus wrapper, and the focused element must be one the page draws,** or key bindings go nowhere. (`docs/window.md`)
- **Every word the window shows goes through `i18n::t`** (or `tf`, `count`, `phrase` for a constant) and is in `crates/emaki-app/locales/words.json` in every language; `cargo test -p emaki-app` fails otherwise. An agent's, git's or the system's own words are not ours and stay as they are, and so do the AI era's terms (model, agent, token, prompt, context, mode, effort…) in every language. (`docs/window.md`, Languages)
- **No panic may leave a task, a callback or a draw.** A panic on the main thread aborts the app, and so does one in a task of gpui's, which runs through `extern "C"`. A third party's parser or reader (markdown, calamine, Parquet, vt100, LaTeX and Typst) runs under `catch_unwind`; the markdown view does so itself (the vendored `parse_content`). A lock another thread may poison is taken past its poison. Never slice a string at a byte offset not known to be a character's start. (`docs/conversation.md`, `docs/platform.md`)
- **A field's keys are the toolkit's, never a field's own.** Every place words are typed but the composer is the toolkit's `Input`, and what a key does in one (up to the start and down to the end of one line, ⇧ with either to select there) is fixed in `vendor/gpui-component`, where every field now and later has it. Do not handle a caret key in one field. (`docs/window.md`)
- **The composer is Onyx's live-preview editor** (`live/`), the one place words are typed that is not the toolkit's field: its keys are its own, and what it sends is what was typed. (`docs/composer.md`)
- **One copy of gpui.** The pin is in `Cargo.lock`, not a `rev` of our own. Changes to the toolkit go in `vendor/gpui-component/`, marked and listed in its `UPSTREAM.md`. (`docs/platform.md`)
- **A picture is drawn through the cache of the place that shows it** (`pictures::Kept`: `pictures::through`, or an `image_cache` of one around a markdown view), never handed to gpui as a path or as bytes: gpui keeps every picture it decodes, and its copy on the GPU, until the app quits. (`docs/optimize.md`)
- **A child process is started with `emaki_core::process::command`, never `Command::new`,** or on Windows each one opens a console window. (`docs/platform.md`)
- **Everything Unix-only is gated with a stated fallback.** Windows and Linux are build targets. (`docs/platform.md`)
- **A card that comes up while a session runs stands at the conversation's end and scrolls with it,** never over the composer. It goes in `render_cards`, its body through `card_scroll`, which caps its height and scrolls both ways. (`docs/live-turn.md`, The cards)
- **What waits on the person is a line of the tray over the composer, and all else a session has going on is a toggle under it, shut until pressed.** Every row is `tray_row`, so all that can be pressed stands at one right edge, level with Stop and the send button, a button with even air in its card. What the agent waits for the person to decide stands in the tray, always in view, not on its card. The agent's own line, at work or waiting, stands by itself under the tray, at that same edge. (`docs/live-turn.md`, The tray, The toggles)
- **A message shown as sent has left Claude Code's prompt.** Return is looked after, and a message that cannot get through says so at once, with the way past it. (`docs/channels.md`)
- **A button is `choice_pill`,** a pill with an icon before its word, and a menu's choice has an icon. A new button is not the toolkit's `Button`. (`docs/look.md`)
- **A shortcut is named as the Mac has it,** and its signs are drawn. For ⌘ and a key bind `secondary-<key>` (Ctrl off a Mac) and write ⌘ in the docs. Wherever the window shows a key, it goes through `key_text` (`kbd_hint`, `tip`), never as characters. A command a person may want other keys for is a `Command` in `shortcuts.rs`, never a binding of its own in `main.rs`, and a label naming its keys goes through `shortcuts::keyed` or `signs`. (`main.rs`, `docs/look.md`, `docs/window.md` Shortcuts)
- **The explainer's and the outline's model calls are real calls of the session's own agent on the person's account.** Cache the answer, ask for no more than is looked at or asked for, and never call one from a test. (`docs/core.md`, `docs/panels.md`)

## Before you edit, read

Open the doc for a file before changing that file. This is not optional for a small change: the traps are in the docs and nowhere else. A subagent handed work on one of these files is told to read the doc too.

| You are about to touch | Read first |
|---|---|
| `emaki-app/src/transcript.rs`; the conversation's list, find, or reload in `workbench.rs`; `emaki-core/src/find.rs` | `docs/conversation.md` |
| The composer, its attachments, the slash and "@" list, drafts, spelling and capitals, the notice and limits row in `workbench.rs`; `live/`; `a11y.rs`; `pictures.rs`; `emaki-core/src/files.rs`, `check.rs`, `limits.rs`, `statusline.rs`; `scripts/statusline.sh` | `docs/composer.md`; the slash list's keys are in `docs/channels.md` |
| The pills, pickers, mode/model/effort notices; `emaki-core/src/options.rs`; `mode_*`, `effort_*`, `model_*`, `options_from` in `driver.rs` | `docs/modes.md` |
| The tray and the toggles (`workbench/tray.rs`), the working row, Stop, `restore_prompt`, question, dialog, permission and background-command cards; the screen readers in `driver.rs` (`*_on_screen`) | `docs/live-turn.md` |
| `emaki-core/src/driver.rs`, `codex.rs`, `pty.rs`, `shell_marks.rs`, `peer.rs`, `terminal.rs`; `emaki-app/src/hub.rs`, `sys.rs`; `reply_via_for`, `via_terminal`, the terminal card and button in `workbench.rs` | `docs/channels.md` |
| `emaki-app/src/term_panel.rs` | `docs/channels.md` (The terminal panel) |
| `emaki-app/src/panels.rs`, `panels/doc_edit.rs`, `branches.rs`, `spelling.rs`, `sublime.rs`, `file_icons.rs`, `html_web.rs`, `html_shot.rs`, `word.rs`, `fetch.rs`; `emaki-core/src/outline.rs`, `doc_edit.rs`, `git.rs`, `fsops.rs`, `indent.rs`, `format.rs`, `office.rs`, `quarto.rs`, `math.rs`, `latex.rs`, `typst_doc.rs`, `parquet_file.rs`, `web.rs`; a table's cells in `files.rs`; the vendored `text/format/quarto.rs` and `text/math.rs` | `docs/panels.md` |
| The sidebar, sessions page, tabs, menus, rename, `route_scroll`, the top strip in `workbench.rs`; `workbench/picker.rs`; `main.rs`; `ui_state.rs`; `format.rs`; `i18n.rs`, `locales/words.json`, any word the window shows | `docs/window.md` |
| Anything a person sees, new or changed: a control, a color, a layout; `workbench/settings.rs`; `look::ACCENTS`; `scripts/icon/`; the README's picture, `scripts/readme/` | `docs/design.md`, then the doc of the part it is in (the settings window: `docs/window.md`) |
| `look.rs`, `fonts.rs`, `assets.rs`, `assets/`, `themes/`, the avatar; `scripts/home-scroll.py` | `docs/look.md` |
| `emaki-core/src/agents.rs`; `emaki-app/src/agents_page.rs`; the Agents entry in the sidebar | `docs/agents.md` |
| `emaki-core/src/build.rs`, `transcript.rs`, `archive.rs`, `model.rs`; anything that reads a Claude Code row or its registry | `docs/transcript-format.md` |
| Bringing in a new agent: a variant of `AgentId`, an adapter, a driver | `docs/new-agent.md`, then the docs it names |
| `emaki-core/src/adapters/`, `search.rs`, `explain.rs`, `store.rs`, `render_md.rs`, `paths.rs`, `config.rs`, `watcher.rs`, `moves.rs`, `remote.rs`, `remote_files.rs`, `browse.rs` | `docs/core.md` |
| `vendor/`, `Cargo.toml`, `.github/workflows/`, release and icon scripts, `update.rs`, `process.rs`, `csd.rs`, any `cfg` for an OS | `docs/platform.md` |
| Checking a change in the window from a script | `docs/probing.md` |
| An optimization pass, or anything that runs at every frame, in a loop or on a timer | `docs/optimize.md`, its log first |
| Bumping the version and cutting a release | `docs/release.md` |

A change that crosses two rows reads both docs. `workbench.rs` is in most rows: go by what the code you are changing does.

## Layout

`crates/` is all of Emaki: no browser, no daemon.

```
Cargo.toml                 workspace; the zed revision is pinned in Cargo.lock
crates/emaki-core/        everything without a window
  src/model.rs               Session / Round / Item / ToolCall, plus AgentId
  src/adapters/              one per agent: claude.rs, codex.rs; index_all()
  src/transcript.rs          JSONL tail-by-offset, peek(), the cheap index
  src/build.rs               Claude rows -> model, turn_state()
  src/archive.rs             copy-first mirror; runs before anything renders
  src/moves.rs               where a project's folder went: the moves the person confirmed, and the guesses offered for a folder that is gone
  src/remote.rs              other computers (Settings, Connected Devices) reached over ssh, their sessions copied here as they are written, an agent started there
  src/remote_files.rs        a remote computer's folders copied here as the files panel opens them, kept the same both ways; the tree's moves made there too
  src/browse.rs              a folder of any computer for the opening panel: what it holds, each one's size and when it was changed, in the order a person reads names; a new folder made there
  src/render_md.rs store.rs  model -> CommonMark on disk
  src/search.rs              FTS5 over every item, ~/.emaki/search.db
  src/driver.rs              a headless `claude -p` child on stream-json, and `Drive`, what any agent's child answers to
  src/codex.rs               Codex driven through its app server: turns, approvals, questions, its modes and models
  src/outline.rs             a conversation's outline: an entry a round, and the labels a small model writes for them
  src/agents.rs              the coding agents there are: whether each is installed here, and how to install one and sign in
  src/options.rs             the modes, models and effort levels an agent offers, as it lists them
  src/explain.rs             opaque tool calls in plain words, via `claude -p`
  src/check.rs               the composer's writing: Harper's English, what counts as prose, the capital a sentence starts with
  src/git.rs                 what git says of a folder's files, as VS Code's explorer shows it
  src/files.rs               a folder's files for "@" in the composer: the list, the match, the tokens; a table's rows, and where a cell of one is written
  src/parquet_file.rs        a Parquet file read for showing: its columns, its row count, its first rows
  src/office.rs              Word, PowerPoint and Excel files read for showing: a document or a deck as markdown, a workbook as sheets
  src/quarto.rs              a Quarto document made ready to read without `quarto render`: its includes pasted in, its variables and metadata filled
  src/math.rs                a formula set by Typst for the file's pane: LaTeX's math by way of MiTeX, Typst's as it is
  src/latex.rs src/typst_doc.rs  a LaTeX or Typst document written as the Quarto markdown the file's pane reads
  src/doc_edit.rs            a markdown file written in where it reads: the way between its text and the text it reads as, its YAML header's lines
  src/fsops.rs               what the files tree does to the disk, as moves to take back and do again; what is removed is held, not thrown away
  src/indent.rs              where a new line starts in the file's editor, by language, and what one step of indent is
  src/pairs.rs               the pairs the file's editor closes as an open is typed and puts around a selection, by language
  src/format.rs              a file put in its language's form when saved: R, by Air built in
  src/update.rs              the newest release, its installer, and putting it in place
  src/process.rs             every child process started, with no console window on Windows
  src/web.rs                 a picture a markdown file shows from an address, fetched
  src/statusline.rs          scripts/statusline.sh built in, installed to ~/.emaki/bin at launch, and the one setting
  src/terminal.rs            the agent's resume command as a script a terminal can be handed
  src/pty.rs                 a terminal of our own with no window: an interactive `claude` on a pty, its screen kept in memory
  src/shell_marks.rs         the shell terminal's shell, started so its prompt marks where what is typed begins (OSC 133)
  src/watcher.rs             notify over every agent's data roots
  src/bin/emaki-core.rs     list | render | build | archive | sync | search | bench | shells | outline | git | files | peers | inbox | options | explain | update | statusline | agents | drive | pty | remote
  tests/core.rs
crates/emaki-app/         the window
  src/hub.rs                 threads: scan -> archive -> index, drivers, watcher
  src/workbench.rs           sidebar, session list, search, composer
  src/workbench/settings.rs  the settings window: its rail, groups, rows, switches
  src/workbench/picker.rs    the opening panel, Emaki's own wherever a folder or files are asked for (Open a Project, Attach, the picture), the same on every computer and system, with the files panel's moves, menu and keys
  src/workbench/tray.rs      around the composer: the tray over it, a held message and the decisions, and the toggles under it, the pages, what runs in the background, the note
  src/transcript.rs          drawing rounds, tool cards, thoughts, subagents
  src/panels.rs              the files panel at a conversation's left, the folder's files as a tree, and the outline in its drawer at the conversation's left, an entry a round; the conversation's margins and their seams
  src/panels/doc_edit.rs     a markdown or Quarto file written in as it reads: the whole file one editor, the composer's, what it does not draw drawn by the reading view over its lines
  src/live/                  the composer's editor, Onyx's live preview: the text drawn as it reads while it is typed, marks hidden unless the caret touches them; field.rs, the names the composer knows it by
  src/agents_page.rs         the agents page: a card an agent, and inside one its set-up steps and sessions
  src/branches.rs            the list of branches and its remote: fetching, making a branch on its sheet, publishing one, the sign-in sheet
  src/file_icons.rs          the tree's icons: Catppuccin's, and which a name gets
  src/pictures.rs            files drawn small: which are pictures, what a thumbnail is drawn from, the tile of any other kind
  src/spelling.rs            a markdown, Quarto or text file checked in its editor as the composer is: the marks, the menu, the correction
  src/sublime.rs             Sublime Text's keys in the file's editor, and only there
  src/word.rs                a Word document written in: WordCraft's engine with the pane's own pages, caret, keys and strip
  src/html_web.rs            an HTML file, a video or a sound in the system's web view, set in the file's pane; hidden while the window draws over it
  src/fetch.rs               gpui's HTTP client, for a picture a markdown file shows from an address
  src/csd.rs                 the window's own buttons and edges where the system draws none (GNOME on Wayland)
  src/html_shot.rs           the same file as a picture by Blitz, where no web view can be set: Linux
  src/term_panel.rs          the shell terminal at a conversation's right, and the agent terminal, the agent's hidden terminal drawn whole in the CLI layout
  src/main.rs                menus, key bindings, the window
  src/sys.rs                 open, reveal, the person's name: per OS; a session's hidden terminal by its pid
  src/ui_state.rs            ~/.emaki/state/ui.json, what the window remembers
  src/shortcuts.rs           the commands whose keys Settings, Shortcuts, changes, the window's and the file editor's: their keys, the bindings made from them, the labels that name them
  src/i18n.rs                the window's words in the person's language; locales/words.json holds them
  assets/icon/               the icon in every size, drawn by scripts/icon/icon.html
scripts/make-app.sh        Emaki.app bundle for a quick local run, ad-hoc signed
scripts/make-icon.sh       remakes assets/icon from scripts/icon/icon.html
scripts/make-readme-gif.sh .github/readme.gif, the README's picture, from the drawing in scripts/readme/ (--dark: .github/readme-dark.gif)
scripts/release-mac.sh     the signed, notarized, Finder-laid-out disk image
scripts/dmg/               the disk image's background and the script that draws it
scripts/splash/            the Windows installer's splash and the script that draws it
scripts/windows-msix.ps1   the Microsoft Store's package, from a Windows build; scripts/windows-store-assets.py draws its tiles
scripts/linux-snap.sh      the Snap Store's package, from a Linux build; its metadata is in crates/emaki-app/linux/snap/
scripts/release-notes.sh   one version's section of CHANGELOG.md, the release notes
scripts/release-check.sh   before a tag: version, lock, changelog, the notary credential, tests, build, Windows type check
scripts/release-publish.sh after CI: the notarized Mac images onto the draft release, then publish
scripts/release-clean.sh   after a release: deletes target/ and dist/, then quits the dev build and opens the installed app
scripts/statusline.sh      Claude Code's status line, ours: prints the line, leaves the rate limits
scripts/relaunch.sh        quit the running Emaki and start the new build, once the agent's turn is over; --installed starts /Applications/Emaki.app
scripts/remote-build.R     from a session on a remote computer: built here, the program and the changes sent to the person's computer and relaunched there; --commit after a commit
scripts/dev-app.sh         start the build in target/debug as an app: on a Mac a bundle opened through the system, never a bare executable
scripts/home-scroll.py     the landscape on the handscroll over the greeting, as line drawings a depth each
docs/                      how each part works and its traps; the index below says which to read; docs/release.md, how to cut a release
CHANGELOG.md               one section per release; the release job reads it
.github/workflows/rust.yml     tests and a build on macOS, Windows, Linux, every push
.github/workflows/release.yml  installers on a v* tag: cargo-packager, Velopack on Windows, the Store's package, the snap
```

**Each document has one job.** This file is what Emaki is, the rules that hold in every session, and where to read next. `docs/` is how each part works and why, and `docs/release.md` how to cut a release, step by step. CHANGELOG.md what each release changed for the person installing it, and README.md a short introduction for GitHub that sends the reader to emaki.lol, whose pages say how each part works.

## Running it

**One dev build at a time.** Two copies share `~/.emaki` and both write `state/ui.json`, and the Dock shows two identical icons. The person keeps the installed Emaki open beside the dev build on purpose; a second dev build is a mistake. A probe copy has its own `EMAKI_HOME` (`docs/probing.md`).

**After a change to the app, relaunch it with `scripts/relaunch.sh`.** The person develops Emaki in Emaki, so at the end of any task that changed the app, build it (`cargo build -p emaki-app`) and run `scripts/relaunch.sh` as the last command before the final reply, without being asked. A change to documents alone needs no relaunch. The script returns at once; fifteen seconds after the turn is over it quits the dev build and starts the new one (`scripts/dev-app.sh`). Those seconds are the person's, to read the reply and start typing: counted from the script's run, they were gone by the end of a long reply, and the app quit under the person's typing. The installed Emaki is never quit: the person works in it beside the dev build. The agent's session is a child of the app, so quitting the app ends the session: the script waits while the session's registry record says `busy`. Never `pkill` by hand from inside the app, and look at a change before the relaunch with a probe copy.

**A session on a remote computer builds on the remote, relaunches on the person's computer, and keeps the person's checkout in step.** When the session runs on another computer through Connected Devices (`SSH_CONNECTION` is set; its first address is the person's computer), the dev build is compiled on the remote, where the computing power is, and goes up where the person sits, never on the remote; nothing is compiled on the person's computer, a laptop whose battery a compile drains: at the end of a task that changed the app, `Rscript scripts/remote-build.R` in place of the build and relaunch here, and after each commit here `Rscript scripts/remote-build.R --commit`. The script sends the changes to the person's checkout of this repository, writing over no file there that is not as its last commit or the script's last send has it (it names any such file and sends nothing), compiles here without debugging information (`target/air`, so the build here keeps its own cache), sends the program there and relaunches it, and after a commit moves the checkout's branch onto the same commit. With no checkout there, or one on another branch or commit, it uses a folder of its own there. Never copy files there by hand: a copy by hand wrote over whatever was there. The relaunch there waits for the turn to end on the copy of this session's registry record that the window there keeps, as it waits on the record here. Without `SSH_CONNECTION`, build and relaunch here as above.

**"Clean up after the release" means `scripts/release-clean.sh`.** It is the last step of a release (`docs/release.md`, step 9), run without being asked and as the last command, from whichever Emaki the session is in. Run that script and nothing by hand: it deletes `target/` and `dist/`, and when the dev build is the one running it quits it after the turn and opens the installed app.

## Writing things down

- A note on how a feature works, a trap, or a fact learned about Claude Code or gpui goes in that feature's file under `docs/`, in its `## Rules` when it is something that must not be broken.
- This file gets a line only for a rule every session must follow whatever it is working on, or a new row in the table above. Keep it under 300 lines.
- Write what is so now and why. An approach that was tried and dropped gets one sentence, and only when someone might try it again. What was checked and how belongs in the reply to the person, not in a doc.
- Do not record what the code says by itself: a constant's value, a pixel size, a list of function names.

## Branches

A branch is named for the version it leads to and what that version is about, as `vX.X.X-<kebab-case>`, at most two words in kebab case: `v0.4.2-session-summary`, `v0.2.5-dictation`. The words come from the release's notes in CHANGELOG.md, its first item where that says it, and are not a vague one like `ux-improvements` or `more-features`. A branch whose work changes course is renamed to fit what it shipped, here and on GitHub.

## Testing

```
cargo test -p emaki-core
cargo build -p emaki-app
```

`tests/core.rs` points `EMAKI_HOME`, `CLAUDE_CONFIG_DIR` and `CODEX_HOME` at a temp tree (`isolated()`); inherit that for anything touching disk. The suite must pass before committing, and `rust.yml` runs it on all three OSes.
