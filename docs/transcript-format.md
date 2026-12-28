# What the transcript teaches

Facts about Claude Code's transcript and registry files that `crates/emaki-core/src/build.rs`, `transcript.rs`, `archive.rs` and `peer` depend on. The code honors each; keep it that way.

## Rules

- **A session's folder is the first `cwd` its rows name.** A row's `cwd` is where the shell stood when the row was written, and a `cd` in a command moves it for every row after. The session is still kept under, and resumed from, the folder it was started in. The index and the built model both take the first, or the header and the file tree show one folder while the sidebar and the terminal are in another.
- **Never feed the archive its own file as a source.** Once a session outlives its original it re-enters the index pointing at the archived copy. Without the guards in `archive.rs`, the rotate-then-copy path renames the destination aside, fails to read the source it just moved, loses the canonical file and rotates again on every sweep. Two independent checks exist because the failure is silent and permanent.
- **Subagent rows are all `isSidechain: true`.** They are a sidechain of the parent but the whole conversation at their own level, so a nested build must not filter on it or it produces zero rounds.
- **Subagents link back explicitly.** `agent-*.meta.json` carries `toolUseId`, naming the exact `Task` call that spawned it. Use that, not contiguous-run guessing, which cannot tell two parallel subagents apart.
- **`ai-title` is not always a title.** Under a named agent, Claude Code overwrites that field with the agent's name. `pick_title` takes the newest title that is neither a known `agentName` nor slug-shaped.
- **A rewritten transcript must replace, not append.** `--resume` and compaction rewrite in place. `TranscriptTail::restarted` signals it (`transcript::file_id` tells a rewrite from an append) and the reader drops its accumulated rows; without that the session doubles.
- **Cache-read tokens are not a total.** Every assistant message re-reads the whole cached prefix. `Usage::total` excludes `cache_read`.
- **`system` rows with `subtype: local_command`** carry the same wrappers as user rows (`<command-name>`, `<local-command-stdout>`). Route them through `strip_wrappers` or raw markup lands in the log.
- **Raw HTML in a transcript is content, not markup.** Someone writing "maybe the `<aside>` option" means those characters. The markdown view must escape it, never render it.
- **User rows Claude Code wrote itself are not prompts.** `build::machine_authored` says which; `turn_state`, `handle_user` and `first_prompt_title` all skip them. See Compaction.
- **A peer row is `isMeta: true` and still a prompt.** The builder and `turn_state` must treat it as one, or the log shows a reply to nothing.
- **A `thinking` block with words in it may be a message.** Claude Code (2.1.291 on) keeps the model's thinking to itself, an empty block, and writes what the model says of its progress between tool calls as a `thinking` block too, which its terminal shows as any message. The block's signature names its kind near its start, `narration` or `thinking` (`build::is_narration`). A narration is reply text. Taken for a thought it was folded shut, and inside a run of tool calls it was out of sight until the run was opened.
- **A session can go on under another id.** Claude Code (2.1.301) moves a conversation into a background session run by its daemon: it copies the whole conversation into a new transcript (`--fork-session`) and ends the old one with a `continued-in` row naming the new id (`continuedInSessionId`), followed by its state rows. The old is history; the new is where the conversation is. `SessionRef::continued_in` says so, and the window lists the newest of a chain alone (`docs/channels.md`, A session that went on).
- **A background agent runs more than once.** Its `<task-notification>` comes each time it stops, and a `SendMessage` whose sidecar says `resumedAgentId` sets it going again (`build::shells_of`). One end is told in several rows, the same words in each (put in the queue, taken out of it, given to the agent), and those written after a resume are of the end before: the call it answers and its usage tell one end from another.
- **An `Artifact` result's sidecar is the page** (`url`, `artifact_id`, `title`, `icon`, `path`, `version`), for a read as for a publish: the call's `action` says which (`build::artifacts_of`).
- **Do not ignore `attachment` rows.** A message sent mid-turn exists only as one.
- **A rule line on Claude Code's screen may carry text.** Test for one with `driver::is_rule` only.
- **Do not assert `from-mode`** in the cross-session envelope.
- **A transcript's file time is not when the session did anything.** Claude Code appends rows with no `timestamp` (`cost-state`, `last-prompt`, `custom-title`, `mode`, `permission-mode`) to a session nobody touched, as a terminal of it closes. A session is as recent as its newest timestamped row (`SessionRef::active`, `active_secs`): the lists are ordered by it and the live grace counts from it. Ordered by the file, a session left the night before went to the top and showed a phase. The file's time is still how a change is noticed.

## Slash commands

A slash command answers its own prompt. `/compact` typed in the terminal is written as a user row saying `/compact` (up to 2.1.319; 2.1.322 writes none, and nothing at all until the command is over, so only the registry says it runs: `docs/live-turn.md`), then the rows the command leaves (`<command-name>` in a user row, or a `system/local_command` row with `commandRun`), and no assistant row. `turn_state` would read the prompt as one waiting on a reply, and the session would read as working until the next turn. So a prompt that is a slash command with a command row of the same name after it is skipped, and the state is the turn before it. A skill (`/review`) leaves no command row and is a prompt like any other.

In the conversation the command's own chip is left out when the prompt above already says it. `/compact`'s output line, "Compacted (ctrl+o to see full summary)", is the terminal's instruction and is dropped, so the round reads as the prompt and the boundary's notice.

A command run before anything was said is the conversation's first message: a round of its own with the command as its prompt (`RoundBuilder::opens_with`, `Source::Command`), as the agent's screen has it. `/clear` heads the session it began. Kept as a chip until a round opened, it was drawn under the first prompt, after the words it came before. Such a round is nobody's message to hand back or wait on.

Only that command's output goes. `RoundBuilder::command` is the command the next output belongs to: a `/model` run later, still in the `/compact` round because no prompt came between, keeps its "Set model to …" line. Tried and dropped: dropping every output in a round that began with `/compact`.

Each of the agent's rows carries the effort its turn ran at (`effort`, beside `perTurnEffort`), which is the session's effort until a `/effort` row comes after it (`handle_assistant`; `docs/modes.md`, What the pills show).

## Shell commands

A command run in the terminal's shell mode (`!ls`) is written as two user rows: `<bash-input>ls</bash-input>`, then `<bash-stdout>…</bash-stdout><bash-stderr>…</bash-stderr>`, and no assistant row. Neither is a prompt: `strip_wrappers` takes both blocks out, so `turn_state` passes over them as it does a slash command's rows and a session is not working after one. The builder makes the first a round of its own (`Source::Shell`, its prompt the command) holding a Bash call that the second fills (`build::shell_of`). A session that has only had commands run in it is named after its first, as `! ls`.

## The rule over the prompt

Once a session has a name (`/rename`), Claude Code writes it on the rule above its prompt ("──── My session ─"). A reader that takes a rule to be a line of "─" and nothing else finds no prompt on a renamed session: `type_message` waits for one that is already there, and a message sent from the window leaves the composer and goes nowhere. `driver::is_rule` is the one test, for the prompt, the suggestion and the dialog: a line that begins and ends as a rule and is mostly one.

## Blank sessions

A session nothing was said in is listed nowhere. `/clear` starts a new transcript under a new id and carries the session's name into it (`custom-title` and `agent-name` rows, then the `/clear` rows), which otherwise shows as two sessions of one name, the second empty. The process stays the same and its registry record moves to the new id; the window follows it (`docs/channels.md`, Going on to another session).

The name rows are written about a fifth of a second before any row that names a folder, and the registry has the new id by then, so the index can read the file in between and list the session with no `cwd`: under its project directory's name, a folder of its own in the sidebar. The window's own record of the session lends the index's its folder, and its name while nothing is said and none was given (`workbench::lend_begun`), and stands beside it until something is said.

`peek` marks a transcript `blank` (`SessionRef::blank`, `transcript::says_something`) when the whole file fits in the head it reads and holds no reply, nothing queued and no prompt. A command that acts by itself (`/clear`, `/resume`) is not a prompt; a skill is.

The index keeps such a session, so the archive copies it like any other. The window drops it as the index arrives (`HubEvent::Index`), and its tab with it, unless it is the one showing or a process of ours is behind it (a session begun here is blank for a moment). `emaki-core list` leaves it out. Once something is said there it is a session like any other.

## Rows that are not read

Claude Code writes a record of every request it sends (`api-request`, `api-request-blob`, `api-request-shape`). Nothing here uses them, and in a long session they are over half the file: 141 MB of one of 261 MB. `transcript::parse_row` passes over any row that starts `{"type":"api-request` without parsing it, which took that session's open from 0.8 s to 0.2 s and made the same conversation. The archive still copies every byte.

## A change that lands during a read

The conversation showing is reloaded when its file changes (`HubEvent::Changed`), and when an index finds its size or time other than when it was last read (`loaded_as`, taken from the file as the load begins). Not by the newest row's time: a session that ends in rows after its last reply had an index time the conversation never reached, and was read whole again at every index, every four seconds. A change that comes while a load is under way must be read again: `reload_wanted` marks it, and the load, once back, runs again. A prompt with a pasted picture is one long row: a load that began as it was being written read the file without it, the small rows 8 ms later were dropped, and nothing else was written until the agent's first words fifteen seconds on, so the person's message was missing meanwhile.

## Messages sent mid-turn

A message sent mid-turn is never a user row. Typed in the terminal or sent from the window while the agent is working, it is absorbed into the running turn (`queue-operation` `remove`, reason `absorbed_mid_turn`) and written as an `attachment` row of type `queued_command` with `commandMode: prompt`, the text or content blocks under `prompt`, and the `origin` a user row would carry. Seventeen such messages on the machine this was built on, none with a user row to match.

`build::queued_prompt` turns the row into the user row it stands for, and `handle_user` opens a round for it in its place, with what the agent did next under it. `image_block_bytes` reads a pasted picture from `attachment.prompt` by the row's uuid. The `task-notification` rows in the same shape are the harness's and stay out. The turn state is untouched: the turn it cut into is still running.

The attachment row is written only when the agent takes the message up, at its next step, which behind a long tool call was half a minute later. What is written at once is the queue: a `queue-operation` row, `enqueue` with the message as `content`, then `dequeue` (the front one starts a turn of its own) or `remove` with the same content (absorbed). `build::Queue` replays them. Whatever is still queued at the end of the file is drawn as a round at the foot of the conversation with `Round::queued` set, saying "Queued, Claude will read it at its next step", until the attachment row lands and the next build puts it where it was taken up. A harness notification in the queue is kept for the order and never drawn. Replayed over every transcript on that machine, 296 enqueues met 222 dequeues and 74 removes, and nothing was left over.

The `enqueue` row has the words only ("[Image #23]…"); the picture is in no row until the message is taken up. `Workbench::dress_queued` puts the attachments of the message as it left the window (`last_sent`) on the queued round when the words match. A message queued from a terminal shows without them.

## Compaction

After the boundary, Claude Code writes the summary it hands the model as a `user` row flagged `isCompactSummary` (and `isVisibleInTranscriptOnly`: its own view hides it too). Read as a prompt it opens a round of the person's, "This session is being continued…", and leaves the session reading as working. `build::machine_authored` covers that row and any `isMeta` row without a peer origin.

The boundary row's `compactMetadata.postTokens` becomes `context_tokens` at that point, so the row under the composer drops to the summary's size when compaction lands, not at the next assistant row.

## Rewinding

Claude Code's rewind (`/rewind`, or Escape twice at an empty prompt) keeps every row in the file and writes nothing when it is done (2.1.341). What it changes is where the next row hangs:

- "Restore conversation": the next prompt is written beside the one rewound to, under the same parent. The messages after that point, answers included, stay in the file as a branch nothing comes down from.
- A compaction Claude Code begins itself has `compactMetadata.trigger` `"auto"`, one typed `"manual"`. An automatic one as a prompt is sent names that prompt's last row as its `logicalParentUuid` (`docs/live-turn.md`, Rules).
- "Summarize from here": a compaction's boundary is written at once, its `logicalParentUuid` the same parent, its `compactMetadata.preservedSegment` the messages kept before it (its `anchorUuid` is the boundary itself). The messages from the point on are the summary.
- "Summarize up to here": a boundary whose `logicalParentUuid` is in no row; it goes on from the messages it kept after the summary (`preservedSegment`, its `tailUuid` the last of them, written before the boundary). Nothing is left. The terminal draws the summary before the messages kept; the window keeps its notice where the boundary is written, as for any compaction, whose boundaries carry a `preservedSegment` too.
- The list only reaches back to the last compaction, and each entry is the message's first line, cut short with "…", over a line about what it changed in the code.

`build::dead_branches` leaves out the branches the conversation left: where a row has two heads under it (prompts, or a boundary by its logical parent, or by the preserved tail when that is in no row), the one the file's last row comes down from is the conversation. A prompt taken back with Escape at once and sent again beside itself is the same shape. Until a row is written after a rewind the file cannot tell it, and the window takes the rounds out itself (`docs/live-turn.md`, Rewinding).

## The inbox

Claude Code 2.1 registers every session in `~/.claude/sessions/<pid>.json` with a `messagingSocketPath` and publishes the token a peer must present in `<pid>.<hash>.key` beside it. The wire is two JSON lines on that socket: an `auth` frame, then a `user` frame whose content is wrapped in Claude Code's own `<cross-session-message from-name="emaki">` envelope. The envelope is what makes the transcript row carry `origin.name` and a clean `origin.body`. `build` keys on those, so a message from the window renders as yours and one from another Claude session as a peer.

**The same words twice go with a space after them.** Claude Code drops a peer's message identical to that peer's last one within thirty seconds (2.1.289: `dedupWindowMs: 30000`, keyed on the sender's name or pid; the terminal says "Dropped a peer message from @emaki (unknown): identical to the previous message from this sender"). It guards against two sessions echoing each other, and also catches a person stopping a turn and sending the message again. `Hub::send_to_inbox` remembers what last went to each session (`inbox_last`) and `peer::send` takes `again`, which adds one trailing space. The envelope keeps it, the message is still read as ours, and the prompt is trimmed where it is drawn. Chosen over a notice, as the case is rare.

**`from-mode`.** Claude Code holds a message that asserts no permission mode when the recipient runs with permissions bypassed, and asks in the terminal. That check is what stops a less trusted process steering a more trusted session, and Emaki is such a process as far as Claude Code can tell. The person's remedy is `crossSessionInbound: accept` in their own settings.

## Probing

- `emaki-core pty` resumes a session on a pty, a renamed one included.
- `emaki-core inbox <id> --again <text>` sends with the trailing space. The drop is keyed on the pid, so two runs of the CLI do not reproduce it; only the app does.
