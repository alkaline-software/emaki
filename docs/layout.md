# Layout

Where each part of Emaki is, a line a file. `crates/` is all of Emaki: no browser, no daemon.

```
Cargo.toml                 workspace; the zed revision is pinned in Cargo.lock
crates/emaki-core/        everything without a window
  src/model.rs               Session / Round / Item / ToolCall, plus AgentId
  src/adapters/              one per agent: claude.rs, codex.rs, antigravity.rs, pi.rs; index_all()
  src/transcript.rs          JSONL tail-by-offset, peek(), the cheap index
  src/build.rs               Claude rows -> model, turn_state()
  src/archive.rs             copy-first mirror; runs before anything renders
  src/moves.rs               where a project's folder went: the moves the person confirmed, and the guesses offered for a folder that is gone
  src/remote.rs              other computers (Settings, Connected Devices) reached over ssh, their sessions copied here as they are written, an agent started there
  src/remote_files.rs        a remote computer's folders copied here as the files panel opens them, kept the same both ways; the tree's moves made there too
  src/browse.rs              a folder of any computer for the opening panel: what it holds, each one's size and when it was changed, in the order a person reads names; a new folder made there
  src/render_md.rs store.rs  model -> CommonMark on disk
  src/search.rs              FTS5 over every item, ~/.alkaline/emaki/search.db
  src/cli.rs                 every agent's session as its own CLI: how each is started and resumed, how its screen is read, its commands, a new session's id
  src/driver.rs              Claude Code's screen readers, and its headless `claude -p` child on stream-json where the setting chooses it
  src/codex.rs               what Codex's app server says with no model called: its models, modes and catalog, archiving a session
  src/antigravity.rs         what the Antigravity CLI says with no session: its models, modes and thinking levels, its limits
  src/pi.rs                  what Pi says with no session: its models, thinking levels and commands
  src/harness.rs             the harnesses built on Pi: Pi and the person's own, what starts each and where its sessions are
  src/workshop.rs            the agents built here, each a folder Pi is started with; the guide to building one, and the skill that names it
  guides/pi-agent.md         the guide itself, written out to ~/.alkaline/emaki/guides at launch
  src/shell_said.rs          commands run in an agent's shell that its transcript does not have, kept and set among the rounds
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
  src/statusline.rs          scripts/statusline.sh built in, installed to ~/.alkaline/emaki/bin at launch, and the one setting
  src/terminal.rs            the agent's resume command as a script a terminal can be handed
  src/pty.rs                 a terminal of our own with no window: an interactive `claude` on a pty, its screen kept in memory
  src/shell_marks.rs         the shell terminal's shell, started so its prompt marks where what is typed begins (OSC 133)
  src/watcher.rs             notify over every agent's data roots
  src/bin/emaki-core.rs     list | render | build | archive | sync | search | bench | shells | outline | git | files | peers | inbox | options | explain | update | statusline | agents | drive | pty | remote
  tests/core.rs
crates/emaki-app/         the window
  src/beside.rs              Emaki as a panel in another app's window: the host's words and ours
  src/beside/                the panel's window, drawn for the host (pane.rs), and the platform it runs on (platform.rs)
  src/hub.rs                 threads: scan -> archive -> index, drivers, watcher
  src/workbench.rs           sidebar, session list, search, composer
  src/workbench/settings.rs  the settings window: its rail, groups, rows, switches
  src/workbench/picker.rs    the opening panel, Emaki's own wherever a folder or files are asked for (Open a Project, Attach, the picture), the same on every computer and system, with the files panel's moves, menu and keys
  src/workbench/folder_home.rs  a panel's home beside another app: the folder's sessions over the composer (`docs/beside.md`)
  src/workbench/probe.rs     a probe copy steered while it runs, and its trace (docs/probing.md, A copy steered live)
  src/workbench/tray.rs      around the composer: the tray over it, a held message and the decisions, and the toggles under it, the pages, what runs in the background, the note
  src/transcript.rs          drawing rounds, tool cards, thoughts, subagents
  src/panels.rs              the files panel at a conversation's left, the folder's files as a tree, and the outline in its drawer at the conversation's left, an entry a round; the conversation's margins and their seams
  src/panels/doc_edit.rs     a markdown or Quarto file written in as it reads: the whole file one editor, the composer's, what it does not draw drawn by the reading view over its lines
  src/live/                  the composer's editor, Onyx's live preview: the text drawn as it reads while it is typed, marks hidden unless the caret touches them; field.rs, the names the composer knows it by
  src/agents_page.rs         the agents page: a card an agent, and inside one its set-up steps and sessions
  src/lane.rs                a row of cards that goes sideways, three in sight, its ends fading: the agents page's two
  src/harness_page.rs        the agents page's "Pi family": a card for each of the person's own, and the page that adds and changes one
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
  src/term_ime.rs            the terminals as a place an input method types in
  src/main.rs                menus, key bindings, the window
  src/sys.rs                 open, reveal, the person's name: per OS; a session's hidden terminal by its pid
  src/ui_state.rs            ~/.alkaline/emaki/state/ui.json, what the window remembers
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

**Each document has one job.** `AGENTS.md` is what Emaki is, the rules that hold in every session, and where to read next. `docs/` is how each part works and why, and `docs/release.md` how to cut a release, step by step. CHANGELOG.md what each release changed for the person installing it, and README.md a short introduction for GitHub that sends the reader to emaki.lol, whose pages say how each part works.
