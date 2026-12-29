# Adding an agent

A harness built on Pi needs none of this: the person adds it on the Agents page (`docs/agents.md`, Built on Pi).

What it takes to bring a coding agent into Emaki, in the order to do it, with what was learned doing it for Codex and the Antigravity CLI. Each step names the doc that has the detail; this file is the list and the order.

**The session is the agent's own CLI.** Every agent runs as the program the person would run in a terminal (`claude`, `codex`, `agy`), on a terminal of ours with no window, started once and kept for as long as the session is open. The rendered layout is a view of that CLI: it reads the conversation from the agent's transcript, types the composer's message into the CLI as the person would, and reads the CLI's screen for what it is doing and what it asks. The CLI layout draws the same terminal whole. Changing layouts changes what is drawn and nothing else: nothing starts, stops or restarts. Claude Code's way of doing this came first, and every agent takes the same path, supplying only its particulars (`emaki_core::cli`).

An agent comes in by two stages, each a release-worthy place to stop: its sessions **read**, then its **CLI as the session**. Claude Code, Codex, the Antigravity CLI and Pi have both.

## Rules

- The rules in `AGENTS.md` hold for every agent, not for Claude Code alone: nothing writes to its transcript, nothing enters its context, no hooks, one writer a transcript, nothing typed in a terminal of the person's.
- Copy first. The agent's sessions are in the archive before anything of its is parsed.
- The window draws an agent's tool calls as the calls it already draws. A new agent adds an adapter and a driver, not cards of its own.
- **One process a session, and it is the agent's CLI.** No editor protocol (`agy acp`), no app server (`codex app-server`), no headless child beside it. Both were tried and dropped: a second process on a conversation either had to be closed for the CLI to be shown, so the CLI restarted at every change of layout, or kept the CLI out altogether. The one exception is Claude Code's headless `claude -p`, which a setting chooses in place of its CLI, never beside it.
- **Nothing in the CLI is answered blind.** A question on its screen is never read as its input (`cli::prompt_words` gives none while `dialog_on_screen` reads one). Codex asks at its start whether to update, with "› 1. Update now" over its foot; once read as the input, a message sent from the window was typed there, Return chose the update, and Codex updated itself and exited with the message lost.
- Every `match` on `AgentId` names each agent. A `_` arm, or an `if` that tests for one agent and gives the rest to the other, sends the new agent down a path written for another. Codex's sessions were handed to `claude --resume` this way.
- No model is called from a test. A driver is checked by hand in a probe copy.

## Before any code

Answer these from the agent's documentation and a session run by hand. The answers decide how far the agent can come in, and whether it should at all.

1. **Can most people sign in to it?** Gemini CLI had an adapter for one commit and lost it when Google closed the program to personal accounts. A card for an agent people cannot use promises more than the app does (`docs/agents.md`).
2. **Where are its sessions, and what files make one?** One file, or a file and things beside it. Claude Code's is four; missing one makes "fully reproducible" untrue.
3. **Does it delete or rewrite them?** After how long, and does a compaction keep the rows before it. This says how much the archive matters for it.
4. **What does a row say, and what does it say twice?** A Codex rollout has the same prompt as a `response_item` and as an item event. Find which is the source before writing a parser.
5. **Where is what the transcript lacks?** A session's name, its folder, its mode. Codex keeps names in `session_index.jsonl`. Open nothing in the agent's home beyond what is needed, and never a credential.
6. **How does it say a turn began and ended?** Explicit rows, or something to infer. The working row and "one writer" both rest on this.
7. **What does its CLI's screen show?** Run it on a pty with `emaki-core tty <folder> --step <secs>:<keys>… -- <argv>` (`EMAKI_TTY_STYLED=1` for the colors, `EMAKI_PTY_LOG=<file>` for every byte it writes) and read: where its input is and how its hint is drawn, a turn running, a message it holds while one runs, each question it asks (leave for a command, a folder to trust, an update at its start) and the key that answers each, the key that stops a turn, where it names its mode, model and effort, and the commands that change them. How its shell takes a command (`!ls`, pasted or only by the key) and whether the transcript has it. Then what it shows of its own that the others do not: notes and warnings (Codex's "⚠ 1 warning", the Antigravity CLI's box over its input), panels it opens over its input, lists a command opens, and its keys (`?` in it, its docs: every one has to reach it, `docs/channels.md`, The terminal panel). Each agent has things of its own; whatever its CLI shows the rendered layout shows too, in the place Claude Code's like thing has: a note behind the bell, background work behind its toggle, a question on its card, anything else on the terminal card as the screen itself. Where the CLI shows only that there is something (a count, a key to view it), the window reads the words itself before the person looks (`Hub::peek_note`), so a card never needs a second press.
8. **Who names a session's id?** Claude Code and Pi take ours (`--session-id`). Codex and the Antigravity CLI name their own at the first message, so the window begins under an id of its own and the terminal follows the CLI's once found (`cli::found_session`, `HubEvent::Moved`, `Workbench::adopt`).
9. **How is a session resumed in its CLI, and a new one begun in a mode, a model and an effort?** Its flags (`cli::argv`).
10. **Can it tell whose turn is running?** Claude Code has a registry. The others have none: the hub writes each of our terminals a record from its screen (`Hub::cli_records`), and a session that reads as mid-turn with no terminal of ours is refused.
11. **Where does it say how full the context is and how much of the account's allowance is spent?** Claude Code writes neither to its transcript and hands both to a status-line script. Codex writes both on every request, so nothing is installed for it. Find the lengths of its usage windows too: they go by plan (five hours and a week on one, thirty days alone on another), so they are read, not assumed.
12. **What is its maker's color?** Its mark and its page wear it.

## Stage one: its sessions read

Read `docs/core.md` (Adapters) and `docs/transcript-format.md` first.

- `model.rs`: a variant of `AgentId`, in `AgentId::all()`, with its id, name, archive folder and speaker.
- `paths.rs`: its home, moved by the variable the agent itself reads (`CODEX_HOME`), so a test can point it at a temp tree.
- `adapters/<agent>.rs`: an `Adapter`. `data_roots` feeds the watcher and the sweep; `owns` must answer for an archived copy too, since the archive keeps the agent's layout; `list` and `peek` are cheap, a stat and the head of a file; an agent whose file has to be read whole to say what a ref says keeps each peek by path until the file, or anything else it was read from, changes (Codex's subagents' rollouts and its session names, the Antigravity CLI's summary and whether a CLI runs), as `transcript::peek` does, since the scan lists every session every few seconds.
- `adapters/mod.rs`: in `all()` and `for_agent`.
- An agent with an archive of its own (Codex's `archived_sessions`) says so (`archives_itself`): `list` flags what is in it as archived, and `archive`, `unarchive` and `delete_own` are the agent's own commands, and the archive copies none of its sessions: an agent that deletes nothing by age has nothing to rescue.
- `archive.rs`: what a session's files are for it. The main file is mirrored for any agent; files beside it are Claude Code's alone until the new agent's are named.
- The parser maps onto the model as it is: a command is a `Bash` call, a patch is `Write` or `Edit` with hunks in `structuredPatch`'s shape, a question is `AskUserQuestion`, a plan is `ExitPlanMode`. Then the window, the markdown and the search need nothing new.
- Set `Session::mode`, the model, the tokens, `turn_open`, and the title. A mode's change mid-session is a line in the round (`docs/modes.md`).
- For the row under the composer (`docs/composer.md`): `Session::context_tokens`, and where the transcript has them `context_window` and `usage_windows`, each window with its own length. An agent whose transcript lacks them needs a source of its own, as Claude Code's status line is, and a place of its own in `Limits`: one agent's windows never overwrite another's.
- `terminal.rs`: its resume command.
- `agents.rs`: its entry, with `reads` set, and install and sign-in commands word for word from its maker (`docs/agents.md`). A mark in `assets/icons/agents/`, named in `MARKS`, and in `workbench.rs` (`agent_icon_path` and the three beside it).
- Its color in `agent_color`: one of the accents in `look::ACCENTS`, which has a shade for each appearance, never the window's accent (`docs/agents.md`, Marks). The agents page takes the same color for everything of the agent's.
- `tests/core.rs`: `isolated()` sets the agent's home variable. Tests build rows by hand and parse them: the doubled rows, a stopped turn, a failed turn, a session from an older release of the agent.
- Check on real sessions: `emaki-core list`, `render`, `search`, then the conversation in a probe copy.

## Stage two: its CLI as the session

Read `docs/channels.md` (The hidden terminal, The terminal panel), `docs/modes.md` and `docs/live-turn.md` first.

- `cli.rs`, an arm in each function: `binary`, `argv`, `names_its_sessions`, `known_sessions` and `found_session`; its screen read by `prompt_words`, `prompt_text`, `working_on_screen`, `dialog_on_screen`, `trust_on_screen`, `held_on_screen`, `shell_on_screen`, `mode_on_screen`, `model_on_screen`, `queued_on_screen` and `notes_on_screen`; and `model_command` and `effort_command`. Every reader is written against screens captured from the agent (`emaki-core tty`) and tested on them in `cli.rs`.
- Nothing else in the hub or the window names the agent to run it. `Hub::start_terminal` runs `cli::argv`, types with `type_message`, stops a turn with the CLI's own key, and gives the window a registry record for an agent with none (`Hub::cli_records`: `busy`, `waiting`, `idle` from the screen). The window's terminal path (`reply_via_for` gives `pty`, `via_terminal`, `read_dialog`, `read_working`, the pills through the CLI's own commands and ⇧Tab read back from the screen) then works as it does for Claude Code.
- What it asks comes up on the terminal card, a question with numbered choices as the card's choices, and anything else as the screen itself.
- What surrounds the conversation is Claude Code's, unchanged: the tray, the toggles under the composer and their cards (`docs/live-turn.md`, The toggles). The agent fills the model they are drawn from: `notes_on_screen` for the bell, in the CLI's own colors; `Session::shells` for its background commands and subagents, from its transcript, with an end once they are over (background work running keeps the session blue); `Session::artifacts` for published pages. Nothing is drawn differently for one agent.
- `Adapter::catalog`: its modes, models, effort levels and slash commands, asked of the agent with no model call and no session. Models are named as the agent's own list names them. No model's name is written into the code.
- A constant for the release its screen was read against, and a note when the one found is newer.

## The window, at each stage

Search `crates/emaki-app` for `AgentId::` and read every place. The ones that were wrong for Codex:

- Anything that starts a process: through `Hub::start_terminal` with the session's agent, never `claude` by name.
- The mode the window says before the transcript does (`unwritten_mode`): an agent that writes a setting when it is made needs none.
- A new session's pills and what it is sent (`codex_next`), and its automatic mode (`options::automatic`).
- The row under the composer (`render_limits`), which was drawn for Claude Code alone and named its two windows by hand.
- A mark's color. Where a mark is gray on purpose it stays gray for the new agent too: an idle session's row, the terminal button until pointed at. A folder follows the accent, whichever agent is live in it.
- The composer's least width is measured, since another agent's pills are longer (`docs/panels.md`).
- The new-session agent picker, the sessions page's badge, the agents page's projects.

## Checking

On an install of the agent with no config of the person's, since a config hides faults and makes them. Wiping one is the person's to ask for. Every turn below is a real call on their account: keep them short.

In a probe copy (`docs/probing.md`), with `EMAKI_GO` steps:

- A new session, and the id the CLI named followed.
- The CLI layout and back, twice: the same process, its screen as it was, nothing restarted.
- A question at the CLI's start (an update, a folder to trust) on the card, a message sent meanwhile waiting for it.
- A session resumed, and a patch shown as a diff card.
- Leave asked: allowed by click, denied by click, answered in the agent's terminal with the card leaving the window.
- A question: drawn, an option clicked, an answer typed.
- Plan mode, the plan's card, and the go-ahead.
- Mode, model and effort changed on an idle session, then read back from the transcript.
- A message queued during a turn. Stop during a turn, and Stop with a card up.
- The agent's own compaction.
- Its least careful mode.
- A picture attached.
- The row under the composer against the agent's own status line or `/status`: the context's share, each window's share and time left. A window that has just reset reads 0%, which is right.
- The model list against the agent's own picker.
- Its mark live and idle in the sidebar, on a tab, in the conversation and on the terminal panel, and its card and page, under an accent that is not its color.
- A turn typed in its terminal showing in the conversation, and a turn sent from the composer showing in its terminal.
- The terminal side on a session not yet started.
- A quit mid-turn and mid-card, then a relaunch.
- A Claude Code session afterwards, since `Drive`, the hub and the panel are shared.
- `cargo test -p emaki-core`, and the build for Windows and Linux.

## Writing it down

- `docs/core.md`: a section under Adapters on its transcript.
- `docs/channels.md`: a section on its CLI: its screen, its questions, its keys.
- `docs/modes.md`: its modes.
- `docs/composer.md`: where its context and usage windows come from.
- `docs/agents.md`: the count in Two lists.
- `docs/layout.md`: the agent's files; `AGENTS.md`, "What this is" where it names the agents.
- `README.md` and `CHANGELOG.md`: what the person installing it gets.
- What is not done for it, in its section of `docs/channels.md`.
