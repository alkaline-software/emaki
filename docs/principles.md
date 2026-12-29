# Principles

What Emaki is built on, the bar every change meets, and the rules that hold in every session, each with why. `AGENTS.md` names them in a line each; this is where they are whole. Emaki grew out of a Python CLI and web daemon, removed on 2026-09-29; git before that date has them.

## The person first

A person opens a page, presses a button, scrolls, closes a window, and each time they expect something. The product does what they expect. This comes ahead of how a thing looks and of what is easy to build, and a rule here that gives people something they did not expect is mended. It is a standard of judgment, with no number to check it by, so of everything that opens, answers a press or follows a gesture, ask:

- **What did they come to do?** It is in front of them at once, at a size they can read, with nothing to set first.
- **How is this kind of thing used?** A document is read down its lines and opens at a comfortable width; a table is larger than any window and opens at 100%. Each kind gets the behavior its use asks for.
- **What will they want the next time?** What was done for a moment (a zoom, a find, a selection) ends with it. How they like to work (a language, an accent, a list or a grid) is kept.
- **What does their hand already know?** A key, a gesture and a press do what the system and the apps used every day have taught.
- **What stands in their way?** A step, a question, a setting, a movement they did not ask for: taken out, or there for a reason that serves them.
- **Would it have to be explained?** Then it is drawn again until it need not be.

Before building, the expectation is written in one sentence ("Someone who opens a table expects…"), and the result is tried as that person, from opening to closing and opening again. A fault someone reports is an expectation that was broken: name it, and look for every other place that breaks it.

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
- **A motion keeps no id.** What comes and goes with anything that has an id inside it moves off our own clock (`Workbench::amount`, `run`, `next_frame`) on itself or on a box with no id, never in a `with_animation` that is there only while it moves or whose id carries the state: in gpui an element's id is part of the id of everything in it, so adding, dropping or renaming it loses their state and a fade inside plays again, a blink. (`docs/design.md`, Rules; `docs/window.md`, Motion)
- **A motion that repeats runs on the window's clock** (`ambient::phase`), never on `Animation::repeat`, which draws the whole window at the display's rate for as long as it runs. The conversation's list, the sidebar and a markdown file are views the window keeps between frames: what they are drawn from must reach them. (`docs/window.md`, Frames)
- **Words are few.** Say what to do once, to someone who can use a computer: no line on how to paste or type a password, and no note that repeats what the control above it already shows.
- **Look before saying it is done:** at all the change shows, hides or moves, and at the layout in a narrow window.
- **Intuition is the only standard.** What a person does in one place works the same in every place like it: what the composer does with a click, a drag past the edge, ⌥⌫, ⌘⌫, ⌘A and Backspace on a selection, the terminal does too, and so does every field, list and pane, now and later. Another app's way (Kaku's, iTerm's) is a reference, never the goal.
- **What looks wrong or feels awkward is a bug,** whatever the cause: another program's output, a convention, a platform's habit. Fix what the person sees, and do not answer with why it is so or that it is meant to be.

## Rules that hold everywhere

Each is here because breaking it loses data or reintroduces a bug that was already fixed once. The doc named after a rule has the full story.

- **Every agent's session is its own CLI, and the rendered layout is a view of it.** One process a session, the agent's CLI on a terminal of ours, started once and kept while the session is open: the composer types into it, the window reads its screen and its transcript, the CLI layout draws it, and changing layouts changes nothing else. No editor protocol, app server or other second process holds a session. What differs from one agent to the next is in `cli.rs` and nowhere else. What surrounds the conversation (the tray, the toggles under the composer, the bell, the cards) is Claude Code's for every agent, filled from the same model, and every key a CLI defines reaches it. (`docs/new-agent.md`, `docs/channels.md`, Every agent's CLI, The terminal panel; `docs/live-turn.md`, The toggles)
- **Nothing writes to a transcript, and nothing enters a session's context.** A rename, a mode, a command: Claude Code makes the change, by its own command typed in its terminal. The one thing of ours a session can have is the skill that names the guide to building an agent, by the person's own switch. (`docs/window.md` on rename, `docs/channels.md`; `docs/agents.md`, Building one)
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
- **What a word is has one answer, `gpui_base::words`.** ⌥ with an arrow or ⌫, a double click and Sublime Text's ⌘D all ask it: the composer, every field, the file editors, the diff and the words a page shows. Chinese and Japanese put no space between words, and a rule of one's own takes a whole sentence of them for a word, or each character. A new place that finds words calls it.
- **The composer is the studio's rendered editor** (`file_view::live`), the one place words are typed that is not the toolkit's field: its keys are its own, and what it sends is what was typed. (`docs/composer.md`)
- **One copy of gpui.** It is 0.3.0 from crates.io, with what the studio changed in `vendor/gpui/` patched in by the root's `[patch.crates-io]`; every manifest says `gpui = "0.3.0"`, and another version or a git source makes a second copy nothing is built against. Changes go in `vendor/gpui/` or `vendor/gpui-component/`, marked `(Studio addition.)`, listed in the folder's `UPSTREAM.md` and taken back to the standards, whose copies these are, byte for byte. Rust is the version in `rust-toolchain.toml`. Build from the root, never inside `vendor/`. (`docs/platform.md`)
- **A picture is drawn through the cache of the place that shows it** (`pictures::Kept`: `pictures::through`, or an `image_cache` of one around a markdown view), never handed to gpui as a path or as bytes: gpui keeps every picture it decodes, and its copy on the GPU, until the app quits. (`docs/optimize.md`)
- **A child process is started with `emaki_core::process::command`, never `Command::new`,** or on Windows each one opens a console window. (`docs/platform.md`)
- **Everything Unix-only is gated with a stated fallback.** Windows and Linux are build targets. (`docs/platform.md`)
- **A card that comes up while a session runs stands at the conversation's end and scrolls with it,** never over the composer. It goes in `render_cards`, its body through `card_scroll`, which caps its height and scrolls both ways. (`docs/live-turn.md`, The cards)
- **What waits on the person is a line of the tray over the composer, and all else a session has going on is a toggle under it, shut until pressed.** Every row is `tray_row`, so all that can be pressed stands at one right edge, level with Stop and the send button, a button with even air in its card. What the agent waits for the person to decide stands in the tray, always in view, not on its card. The agent's own line, at work or waiting, stands by itself under the tray, at that same edge. (`docs/live-turn.md`, The tray, The toggles)
- **A message shown as sent has left Claude Code's prompt.** Return is looked after, and a message that cannot get through says so at once, with the way past it. (`docs/channels.md`)
- **A button is `choice_pill`,** a pill with an icon before its word, and a menu's choice has an icon. A new button is not the toolkit's `Button`. (`docs/look.md`)
- **A shortcut is named as the Mac has it,** and its signs are drawn. For ⌘ and a key bind `secondary-<key>` (Ctrl off a Mac) and write ⌘ in the docs. Wherever the window shows a key, it goes through `key_text` (`kbd_hint`, `tip`), never as characters. A command a person may want other keys for is a `Command` in `shortcuts.rs`, never a binding of its own in `main.rs`, and a label naming its keys goes through `shortcuts::keyed` or `signs`. (`main.rs`, `docs/look.md`, `docs/window.md` Shortcuts)
- **The explainer's and the outline's model calls are real calls of the session's own agent on the person's account.** Cache the answer, ask for no more than is looked at or asked for, and never call one from a test. (`docs/core.md`, `docs/panels.md`)
