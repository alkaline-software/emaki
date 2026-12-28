# Copilot

A small model of the person's own AI subscription, reached through the command line they already have (Claude Code, Codex, Antigravity): what comes next in a text, shown in gray after the caret, and a question asked once (Emaki's explanations, labels and overviews). One crate for every product, the same byte for byte; it names none and has no window.

## Rules

- **Nothing is asked until a person turns it on**, and the row that turns it on says whose servers the words around the caret go to.
- **A file that may hold a secret is never sent** (`place::sent`): `.env` files, keys, certificates, anything named for credentials, secrets or passwords, what is in `.ssh`, `.aws` and `.gnupg`; nor a text with a private key in it, nor a file over a megabyte.
- **What is sent is the file's name, what it is written in, at most 4,000 characters before the caret and 1,000 after** (`Place::cut`), one outside ASCII counted as three. No path, no other file.
- **The file is data.** The prompt says so before it and after it, the marks of the question are taken out of it, and the answer is never more than gray text: it is read out of its own marks (`<insert>`), cut to twelve lines, and put in the text by a key alone.
- **A child has no tools, no settings of the person's, no MCP servers, keeps no session, and runs in an empty folder** (`talk::args_of`, `a_child_has_no_tools_no_settings_and_keeps_nothing`, `antigravity_keeps_nothing_it_was_asked`). Never `--bare`: it does not read a subscription's sign-in.
- **A question finds nothing of the one before it.** A process that cannot be made to forget is not asked twice (`Talk::settle`).
- **The person's credentials are the agent's own affair.** Nothing here reads, copies or moves them. An agent is given another home only where its sign-in is found without one, so the home holds no copy: Antigravity's, whose sign-in is the system keychain's.
- **Every child is ended with what started it**: its wire is its standard input, which the system shuts when a product ends in any way, and an agent whose wire is shut ends.
- **No timer looks for anything.** The one thread that waits sleeps until the process longest at rest has had its rest, and ends with the last.

## How it works

- `agent.rs`: the agents, what each offers, the fast one of its models, and `House`, what a product gives: where the programs are, their environment, an empty folder. What a person is told of each is here too: whose servers the words go to, the command that signs in, the page on installing it.
- `talk.rs`: one process and its wire.
  - Claude Code: `claude -p` with stream-json both ways. `initialize` answers with the models and whether anyone is signed in, for nothing. A question is a user message, stopped by an `interrupt`. After it goes `/clear`, which Claude Code answers itself in about a quarter of a second with no call and no tokens; its `conversation_reset` is the proof, and a release that sends none is started anew for each question. The model and the system prompt are the command line's, so a process is for one pair of them.
  - Codex: `codex app-server` on its standard input and output. A question is a thread of its own, `ephemeral`, with `isolatedDynamicTools`, no dynamic tools and no environment: none of the person's instructions, MCP servers or Codex's own tools are in it. An ordinary thread has the person's `AGENTS.md` and the tools, some 5,000 tokens before a word of the question. A release that does not know the word is told by the `instructionSources` of its reply, before anything of the file is sent (`Failure::Old`). It is an experimental part of Codex's wire: when suggestions stop coming after an update of Codex, look there first.
  - Antigravity: `agy acp`, the wire editors speak to it on (the Agent Client Protocol). A question is a session of its own; `session/close` ends it and the next one is begun at once, in some hundredths of a second, so a question waits for the model alone. `session/new` answers with the models, each with its levels of thinking apart (a question has the least), or says that nobody is signed in. Its print mode (`agy -p`) has one conversation a process, so each question would wait for a program to start: it is not used.
- `antigravity.rs`: Antigravity's home. It has no word for a session that is not kept, and writes each with its transcript, its title and a log in the folders of its home, where the person's list is read from. It is given a home of the product's (`--gemini-dir`, beside the empty folder its sessions are in), with an empty file where each of those folders would be: it goes on in memory and leaves nothing. The system prompt is an agent there with `excludeDefaultComponents` and no tools; without that word it has Antigravity's own instructions and every tool. One tool is left with it, `manage_task`, which lists and stops the shell commands a session has started; a session here can start none. A release that does not know the home's word ends as it starts (`Failure::Old`). When a new release of Antigravity comes, ask it one question by hand (Checking it) and look in that home for the words.
- `pool.rs`: the processes between questions. Started at the first question (or by `warm`, as typing begins), one of a kind kept, let go after three minutes with nothing asked. Questions asked at once have a process each. One found dead is started again, once.
- `place.rs`: what is sent, the prompt, how to go on in what is no plain file (`manner`, by what the editor calls it: a heading in a Word document, a slide, a formula), and the reading of an answer: what stands before or after the caret already is not said again, words after the caret on its line keep it to one line.
- `copilot.rs`: one question at a time, the newest; the one before it is stopped. An answer is kept by the words on both sides of the caret (200 of them), and what is left of it as its letters are typed. At most 30 questions a minute. After an agent that is missing or signed out nothing is asked for a minute, after a limit reached for five. `look` is what a product's settings ask as they are shown and as their window comes to the front: whether the agent is ready, and with which models. Found ready again, suggestions go on at once.

A question is asked by an editor when typing has rested for 300 ms (`file-view`'s `suggest.rs`).

## What a product does

Make a `House` (`House::usual` finds the programs where a person's tools are), a `Pool` and a `Copilot`; `Copilot::set` with the settings, none when off; hand it to the panes as a `file_view::suggest::Suggest`. For a question asked once: `Pool::ask`, on a thread of its own. `Copilot::look` says who is signed in and which models there are, with no model called but to try a sign-in that has just been refused (`Pool::offer` is the same with nothing tried).

## Checking it

`cargo test -p copilot` runs it all against `examples/fake_agent.rs`, a program that speaks all three wires and calls nothing; the same stands in for an agent in a product's probe (`STUDIO_CLAUDE=<it>`, `STUDIO_CODEX=<it>`, `STUDIO_ANTIGRAVITY=<it>`; its variables are at its head). With a real model, by hand: `COPILOT_REAL=claude` (or `codex`, `antigravity`) `COPILOT_PLACES=<json> cargo test -p copilot --test kept real -- --ignored --nocapture`, where the JSON is `[["main.rs", "rust", "text with | at the caret"], …]`; it prints what came, how long it took and its tokens.

Measured in December 2026 (Claude Code 2.1.358, Codex 0.180, an M-series Mac under load), from the question to its answer; the editor's 300 ms come before it and the drawing is within a frame after:

| | time | tokens in | tokens out |
|---|---|---|---|
| Claude Code, Haiku 4.5 | 0.6 to 1.7 s | 850 to 1,000 for a short file, 1,900 to 4,200 for one as long as is sent | 10 to 55 |
| Claude Code, Sonnet | 0.8 to 1.6 s | 1,000 to 1,200 for a short file | 13 to 41 |
| Antigravity 1.6.4, Gemini Helium | 2.2 to 2.6 s, the first 2 s more, one of six 9 s | 720 to 750 for a short file | 50 to 180, its thinking among them |
| Codex, its fast model | 1.4 to 2 s, the first 2 s more | 530 to 550 for a short file | 16 to 30 |

The eighth question of a process cost what the first did. Nothing is read from a provider's cache: a question is shorter than what is kept there. At rest a Claude Code process takes 47 MB, Codex 36 MB and Antigravity 134 MB, and none any time to speak of.
