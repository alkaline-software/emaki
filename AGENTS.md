# AGENTS.md

## What this is

**Emaki** is a desktop app (Rust + GPUI, `crates/`) that keeps every coding-agent session on this machine byte for byte, renders each to markdown, searches all of them, and lets you continue a Claude Code, Codex, Antigravity CLI or Pi session, or one of a harness built on Pi, from the window. Nothing here enters a session's context window, and nothing ever writes to a transcript.

This file is the map: what Emaki is, the rules in a line each, and which doc to read before touching what. The detail is in `docs/`, and each rule's whole story is in `docs/principles.md`.

## The one idea

**Copy first, render second.** Claude Code deletes transcripts after 30 days, so `archive::sweep` copies every session before anything else touches it, and the archive is a source beside the live files. The JSONL transcript is the source of truth, a session is four files, and the model is a pure function of them. Never rebuild a conversation from hooks. (`docs/principles.md`, The one idea; `docs/transcript-format.md`)

## The standard

Emaki is held to the bar of the work that wins Awwwards, the Webbys and the FWA, unasked. Read `docs/design.md` before changing anything a person sees, and `docs/principles.md`, The standard, for each of these:

- Nothing changes from one frame to the next, and no motion pauses at its end. (`docs/window.md`, Motion)
- What is cut fades at that edge; nothing square stands in a round corner.
- A motion keeps no id; a motion that repeats runs on the window's clock. (`docs/design.md`; `docs/window.md`, Frames)
- Words are few. Look at everything a change shows, hides or moves before saying it is done, in a narrow window too.
- Intuition is the only standard: what a person does in one place works the same in every place like it.
- What looks wrong or feels awkward is a bug, whatever the cause.

## Rules that hold everywhere

- **The person first.** Someone opens, presses, scrolls or closes a thing expecting something, and the product does that. Before building, write the expectation in one sentence; what was done for a moment (a zoom, a find) is not remembered; a fault reported is an expectation broken, looked for everywhere. (`docs/principles.md`, The person first)
Each is here because breaking it lost data or brought back a fixed bug. Why, and how, is in `docs/principles.md`, Rules that hold everywhere, and the doc named.

- Every agent's session is its own CLI on a terminal of ours, and the rendered layout is a view of it; what differs between agents is in `cli.rs` alone, and the tray, toggles, bell and cards are Claude Code's for every agent. (`docs/new-agent.md`, `docs/channels.md`, `docs/live-turn.md`)
- Nothing writes to a transcript, and nothing enters a session's context. (`docs/channels.md`)
- Copy first: `archive::sweep` before anything renders. (`docs/transcript-format.md`)
- No hooks, ever. (`docs/core.md`)
- A project is shown by its folder's name, through `Workbench::label`; its key never reaches the screen. (`docs/window.md`)
- A word of the panel's protocol is never renamed, changed or required: apps that host it stay as they are. (`docs/beside.md`)
- One writer per transcript: never a second Claude Code on a running turn. (`docs/channels.md`)
- Nothing is typed in, sent to or ended in a terminal of the person's, and no terminal app is asked anything. (`docs/channels.md`)
- Never `--bare` on a `claude` child; strip every `CLAUDE*` variable but `CLAUDE_CONFIG_DIR`. (`docs/channels.md`)
- Never assert `from-mode` on an inbox message. (`docs/transcript-format.md`)
- Never press ⇧Tab a counted number of times to reach a mode. (`docs/modes.md`)
- Waiting on the terminal is waiting on a state, never a length of time. (`docs/channels.md`)
- Whatever an agent asks is shown, on its card or on the terminal card. (`docs/channels.md`)
- Never splice a list item the reader may be inside. (`docs/conversation.md`)
- A click the window swallows goes through `swallow_click`. (`docs/window.md`)
- Every input sits in a focus wrapper, on an element the page draws. (`docs/window.md`)
- Every word the window shows goes through `i18n::t` and is in `locales/words.json` in every language. (`docs/window.md`, Languages)
- No panic may leave a task, a callback or a draw. (`docs/conversation.md`, `docs/platform.md`)
- A field's keys are the toolkit's, never a field's own. (`docs/window.md`)
- The composer is `file_view::live`'s editor, with keys of its own. (`docs/composer.md`)
- One copy of gpui; changes to the toolkit go in `vendor/gpui-component/`, and back to the standards. (`docs/platform.md`)
- A picture is drawn through the cache of the place that shows it. (`docs/optimize.md`)
- A window at rest draws nothing: what moves by itself is a `live`, a long list builds the rows in sight, and no `gpui: waste` line is left. (`docs/window.md`, Frames)
- A child process starts with `emaki_core::process::command`. (`docs/platform.md`)
- Everything Unix-only is gated with a stated fallback. (`docs/platform.md`)
- A card that comes up while a session runs stands at the conversation's end, through `render_cards` and `card_scroll`. (`docs/live-turn.md`)
- What waits on the person is a line of the tray; all else is a toggle under the composer. (`docs/live-turn.md`)
- A message shown as sent has left the agent's prompt. (`docs/channels.md`)
- A button is `choice_pill`. (`docs/look.md`)
- What the pointer lights fades, and a motion turned round goes on from where it is: never gpui's `hover` style, never a clock of its own. (`docs/window.md`, Motion)
- A shared crate is the standards' byte for byte: a change to one goes back there. (`docs/platform.md`)
- A shortcut is named as the Mac has it, drawn through `key_text`, and one a person may change is a `Command` in `shortcuts.rs`. (`docs/window.md`, Shortcuts)
- The explainer's and the outline's model calls are the person's: cached, asked only as needed, never from a test. (`docs/core.md`, `docs/panels.md`)

## Beginning and ending a piece of work

Work on the app begins on a new branch named for the version it will be, and ends on `main` once that version is out. The steps are the same in every product of the studio's: `docs/git.md` in the standards (`../standards/docs/git.md` where that repository is beside this one, else https://github.com/alkaline-software/standards/blob/main/docs/git.md). Read it before the first git command. In short:

- Where the person has not said whether they want a plan or the work begun, ask. A plan makes no branch.
- To begin: nothing uncommitted or unpushed is left on the branch at hand, `main` is switched to and level with GitHub (`git pull --ff-only`), and a new branch from it is pushed, `vX.Y.Z-<what it is about>`, one word or two in kebab case. A small version (小版本) adds one to the last number; a big one (大版本) adds one to the middle number and sets the last to 0.
- To end, after the release (`docs/release.md`, its last step): the branch is committed and pushed, merged into `main`, and `main` is switched to.

## Before you edit, read

Open the doc for a file before changing that file. This is not optional for a small change: the traps are in the docs and nowhere else. A subagent handed work on one of these files is told to read the doc too.

| You are about to touch | Read first |
|---|---|
| `emaki-app/src/transcript.rs`, `found.rs`, `workbench/export_talk.rs`, `finding.rs`, `sizing.rs`; the conversation's list, find, or reload in `workbench.rs`; `emaki-core/src/find.rs` | `docs/conversation.md` |
| The composer, its attachments, the slash and "@" list, drafts (`workbench/drafts.rs`, `recall.rs`), spelling and capitals, the notice and limits row in `workbench.rs`; `a11y.rs`; `pictures.rs`; `emaki-core/src/files.rs`, `limits.rs`, `statusline.rs`; `scripts/statusline.sh` | `docs/composer.md`; the slash list's keys are in `docs/channels.md` |
| The pills, pickers, mode/model/effort notices; `emaki-core/src/options.rs`; `mode_*`, `effort_*`, `model_*`, `options_from` in `driver.rs` | `docs/modes.md` |
| The tray and the toggles (`workbench/tray.rs`), the working row, Stop, `restore_prompt`, question, dialog, permission and background-command cards; the screen readers in `driver.rs` (`*_on_screen`) | `docs/live-turn.md` |
| `emaki-core/src/cli.rs`, `driver.rs`, `codex.rs`, `antigravity.rs`, `pi.rs`, `pty.rs`, `shell_marks.rs`, `shell_said.rs`, `peer.rs`, `terminal.rs`; `emaki-app/src/hub.rs`, `sys.rs`; `reply_via_for`, `via_terminal`, the terminal card and button in `workbench.rs` | `docs/channels.md` |
| `emaki-app/src/term_panel.rs`, `term_ime.rs` | `docs/channels.md` (The terminal panel) |
| `emaki-app/src/panels.rs`, `panels/file.rs`, `branches.rs`, `pull_all.rs`; `emaki-core/src/outline.rs`, `git.rs`, `fsops.rs` | `docs/panels.md` |
| `crates/file-view`, `file-core`, `file-browser`, `settings-panel`, `icons`, `cursors`, `copilot`, or `vendor/`: the studio's, the same in every product | that crate's `docs/`, then `docs/platform.md` (What is the studio's): a change goes back to `../standards` |
| The sidebar, sessions page, tabs, menus, rename, `route_scroll`, the top strip in `workbench.rs`; `workbench/away.rs`, `usage_page.rs`, `searching.rs`, `showing.rs`, `quitting.rs`; `browser.rs`; `main.rs`; `ui_state.rs`; `format.rs`; `i18n.rs`, `locales/words.json`, any word the window shows | `docs/window.md` |
| Anything a person sees, new or changed: a control, a color, a layout; `workbench/settings.rs`; `look::ACCENTS`; `scripts/icon/`; the README's picture, `scripts/readme/` | `docs/design.md`, then the doc of the part it is in (the settings window: `docs/window.md`) |
| `look.rs`, `fonts.rs`, `emaki-core/src/faces.rs`, `you.rs`, `assets.rs`, `assets/`, `themes/`, the avatar; `scripts/home-scroll.py` | `docs/look.md` |
| `emaki-app/src/beside.rs`, `beside/`, `sys::beside`, `vendor/gpui/crates/gpui_platform_apple`, `beside::on()` anywhere, a new way between projects: the panel in another app's window, its protocol | `docs/beside.md` |
| `emaki-core/src/agents.rs`, `harness.rs`, `workshop.rs`, `guides/`; `emaki-app/src/agents_page.rs`, `harness_page.rs`, `lane.rs`; the Agents entry in the sidebar | `docs/agents.md` |
| Building or changing a Pi agent of the person's ("build a Pi agent in Emaki that …") | `crates/emaki-core/guides/pi-agent.md`, and follow it |
| `emaki-core/src/build.rs`, `transcript.rs`, `archive.rs`, `model.rs`; anything that reads a Claude Code row or its registry | `docs/transcript-format.md` |
| Bringing in a new agent: a variant of `AgentId`, an adapter, a driver | `docs/new-agent.md`, then the docs it names |
| `emaki-core/src/adapters/`, `search.rs`, `usage.rs`, `prices.json`, `explain.rs`, `store.rs`, `render_md.rs`, `paths.rs`, `config.rs`, `watcher.rs`, `moves.rs`, `remote.rs`, `remote_files.rs`, `browse.rs` | `docs/core.md` |
| `vendor/`, `Cargo.toml`, `.github/workflows/`, release and icon scripts, `update.rs`, `process.rs`, `csd.rs`, any `cfg` for an OS | `docs/platform.md` |
| Checking a change in the window from a script | `docs/probing.md` |
| Working from a session on a remote computer: `scripts/remote-build.R`, `relaunch.sh --record`, ssh to the person's computer | `docs/remote.md` |
| An optimization pass, or anything that runs at every frame, in a loop or on a timer | `docs/optimize.md`; what past passes found is asked of `Rscript scripts/records.R optimize`, never read whole |
| Bumping the version and cutting a release | `docs/release.md` |
| Where a file is, what a script does | `docs/layout.md` |
| Running the dev build, relaunching, a remote session, cleaning up after a release | `docs/running.md` |

A change that crosses two rows reads both docs. `workbench.rs` is in most rows: go by what the code you are changing does.

## Running it

`docs/running.md` has the whole of it. In short:

- One dev build at a time, beside the installed Emaki, which is never quit. A probe copy has its own `EMAKI_HOME` (`docs/probing.md`).
- After a change to the app, `cargo build -p emaki-app`, then `scripts/relaunch.sh` as the last command before the reply, unasked. Never `pkill` by hand.
- With `SSH_CONNECTION` set, `Rscript scripts/remote-build.R` in place of both, and `--commit` after a commit (`docs/remote.md`).
- "Clean up after the release" means `scripts/release-clean.sh`, as the last command.

## Writing things down

- A note on how a feature works, a trap, or a fact learned about Claude Code or gpui goes in that feature's file under `docs/`, in its `## Rules` when it is something that must not be broken.
- This file gets a line only for a rule every session must follow whatever it is working on, or a new row in the table above, and that line is one sentence and a doc to read. The story, the trap and the fix go in the doc (`docs/principles.md` for the rules). Codex reads at most 32 KB of instruction files, this one and its global one together, and cuts the rest off; Claude Code reads it at every session. Keep it short.
- Write what is so now and why. An approach that was tried and dropped gets one sentence, and only when someone might try it again. What was checked and how belongs in the reply to the person, not in a doc.
- Do not record what the code says by itself: a constant's value, a pixel size, a list of function names.

## Testing

```
cargo test -p emaki-core
cargo build -p emaki-app
```

`tests/core.rs` points `EMAKI_HOME`, `CLAUDE_CONFIG_DIR` and `CODEX_HOME` at a temp tree (`isolated()`); inherit that for anything touching disk. The suite must pass before committing; a release runs it on Windows and Linux too, in the machines on this Mac (`docs/release.md`, step 5).
