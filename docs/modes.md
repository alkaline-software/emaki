# Mode, model and effort

About `crates/emaki-core/src/options.rs` and `driver.rs` (the lists, their words and colors), the pill code in `crates/emaki-app/src/workbench.rs`, and `render_notice` in `crates/emaki-app/src/transcript.rs`.

## Rules

- Nothing in the window names a mode, a model or a level. They are the agent's own lists (`Options`), so a release that adds a model shows it with no change here, and another agent brings its own.
- Never count ⇧Tab presses to aim at a mode. The order depends on session flags nothing outside can read (`isBypassPermissionsModeAvailable`, `isAutoModeAvailable`, a gate), and a mode after plan can be bypass. Counting twice ended in the wrong mode on a live session. One press for one press, and the pill shows where it landed. A mode picked from the list is walked to the same way (`walk_mode`): one press, the screen read, and another press only once the screen names another mode that is not the one picked.
- Nothing is sent while a walk is on its way. A mode it passes through is not one the person chose, and can be the one that asks nothing.
- No wait here is a length of time. `terminal_ready` and `watch_terminal` wait on states; a slow machine takes as long as it takes.
- Never type into a terminal whose registry record says `waiting`: a login, a trust screen or a dialog would take the keys.
- A pick is over by the registry's word, not by the status line or the transcript moving: after a fresh open the status line's first run can differ from a stale file and the resume writes rows, so the window came back before anything was chosen.
- A status change alone does not end a pick: on 2.1.289 the record goes `busy`, `waiting` 7 ms later, then `idle` at the choice or at Escape.
- A terminal session takes no setting over its inbox: it reads everything as prose, and a `control_request` frame is dropped without a reply (2.1.284). The terminal's own picker or key is the only way in.
- A mode picked for one new session is that session's alone, and every new one begins at the default again. The default is set in Settings, Agents, and nowhere else. (What a new session begins in)
- A mode that lets everything through (bypass, Full Access) is never a default the person did not choose here.
- Every color is a light and dark pair and the window's appearance picks the side, whatever theme the person's terminal is on.
- Mid-turn in a terminal of the person's, a mode, a pick or a command is refused with a line saying to wait (`theirs_busy`): no second Claude Code is started on a running turn.

## The lists

`options.rs` holds what an agent offers (`Options`: `modes`, `models` each with its `efforts`, and the key for the agent's default model). An adapter fills it (`Adapter::catalog`, which also carries the slash commands); an agent the app cannot drive offers nothing.

Claude Code (`driver::options_from`, checked against 2.1.289):

- Models: the `models` of a headless child's `initialize` reply, each with `value`, `displayName`, `description`, `resolvedModel` and `supportedEffortLevels` (Haiku takes none, the 4.6 models no `xhigh`).
- Modes: the choices `claude --help` lists for `--permission-mode`, the only place they are listed. `manual` there is `default` on the wire.
- Effort levels at large: `--effort`'s.
- The wire gives no words, so `driver::mode_words` and `effort_words` carry Claude Code's titles and a line on each known name. A name never met is made readable (`options::humanize`) and offered all the same.

`Hub::options_for(agent, cwd)` answers per folder once that folder has been asked (a session there opened, or a driver started), else with the last answer from anywhere, at launch `cache/options.json`. It never starts a read. `emaki-core options [folder]` asks and prints.

## Names and colors

A pill says the agent's name for the choice (`mode_name`, `model_name`), with "mode" after a one-word mode and "effort" after a level; `driver::model_label` reads an id not on the list. On pills and in the conversation's lines (`PillText`, `render_notice`) the value is semibold.

- A mode's color is the agent's own when it has one (`Choice::color`): Claude Code's footer colors, read out of the 2.1.289 binary into `driver::mode_color`. Otherwise one by its place on the list (`workbench::ramp`, `RAMP`).
- An effort's color is the `/effort` slider's (`driver::effort_color`). Max, a moving rainbow there, is the seven colors through the letters, still (`Choice::spectrum`, `workbench::tinted`; `SPECTRUM_LIGHT` in a light window).
- The model is uncolored.

Tried and dropped: the mode's color read off the terminal and used in both appearances; effort levels colored by their place alone.

## What a new session begins in

Decided by the owner on December 29, 2026: a mode is chosen for the job at hand (a plan here, Full Access there) and ends with it, where a model and an effort are habits and are kept. A mode picked for one new session used to become every later one's, in every project.

- **A pick is the session's.** On a session begun and not sent to, the pill's list and ⇧Tab both keep the mode under that session and that agent (`modes_picked`, `options::Picked`), in memory, and write no setting. Two such sessions in two tabs each have their own, and an agent changed for another and back finds its pick. As the first message goes, the mode the session was begun in is kept the same way, so Settings changed a moment later does not change what its pill says.
- **The default** is `options::begins_in`, the same for every way a session is begun (a folder's plus, ⌘T, ⌘O, the Finder, the panel's home, a harness's page, a folder on another computer), since all of them end in `new_session_in` and are started by `send_message`. In order: the mode set in Settings (`driver.default_mode` for Claude Code, the first of `codex_next` and `agy_next`); the one the person's own config of the agent names; the agent's automatic mode (`options::automatic`): `auto` for Claude Code and the Antigravity CLI, `workspace` ("Approve for Me") for Codex. Pi has no modes.
- **The agent's own config is a choice too** (`permissions.defaultMode`, Codex's `sandbox_mode`, `approval_policy` and their like), and someone who had it ask more is not moved to a mode that asks less. The CLI is then told nothing and goes by its config, and the pill names that mode. One that lets everything through is passed over for the automatic mode. Claude Code's is read from its settings files (`driver::own_mode`), a folder's among them, since a headless child says `default` both for none set and for Manual set; another computer's is heard from its headless child, where Manual set cannot be told from none.
- **Where the automatic mode cannot be had** the CLI is told nothing, and the pill says what it begins in by itself: Manual for Claude Code, which it also falls back to when asked for an auto it has not. That is so where the agent's list has no such mode, where the model has none (`supportsAutoMode`, `ModelChoice::no_auto`), where Claude Code's settings turn it off (`disableAutoMode`), and on another computer whose Claude Code is older than `driver::AUTO_SINCE`, which could end at once on a word it does not know. An account the server refuses auto to is known only once the session is up, and the pill then goes by the screen. An agent never heard from is told nothing, and its pill says "Mode".
- **What was kept before stays**: a mode in `driver.default_mode`, `codex_next` or `agy_next` is the default as it was. An empty `driver.default_mode` is none chosen. Until 0.8.4 Manual picked in Settings was kept as empty too, and the whole config is written at any change, so the two cannot be told apart and both now begin in auto; Claude Code, told nothing, already began there from 2.1.283. Manual is kept as `default` from now on.
- **A session continued goes on in its own mode.** A headless child started on one is given the mode it was left in (`left_mode`), never the default.

## Codex's modes

One key for two things Codex keeps apart (`codex.rs`): a permission profile (`read-only`, `workspace`, `danger-full-access`, or one the person's config adds; each sent with the approval policy Codex's own presets pair it with) and its plan collaboration mode (`plan`), which sits over a profile and goes back to it. Every change sends the collaboration mode whole, since it carries a model and an effort that win over the plain ones.

`ask` is the workspace with the person asked where Codex would look itself (`docs/channels.md`, Codex, Its modes).

All three pills are lists for Codex, on a session begun and not sent to too: a session not started keeps its mode for itself (What a new session begins in) and its model and effort for every new one (`codex_next`, in `ui.json`), and a started one is told in Codex's own lists (`codex_set`, `codex_pick`). The mode is picked, not stepped to: a click that could land on Full Access by its place in a list is not offered. ⇧Tab is Codex's own: into plan and back. `workspace` is "Approve for Me", as Codex's own list has it. The model's list begins with the one the person's config names, which is what a session with none picked starts on. The mode shown is the one Codex wrote down (`thread_settings_applied`, written the moment it is in it), whoever changed it and wherever, and never the one picked: Full Access asks first ("Enable full access?"), and the pill once said Full Access while that question stood unanswered and unseen. The question is on its card like any other; no to it goes back to Codex's list, which is closed (`CliTerm::list_under`). A list's command is typed again while Codex refuses it as it starts (`Hub::open_lists`), or the level picked for a new session was lost. A model that does not take the level the session is on goes to its own default.

## The Antigravity CLI's modes

Auto is the CLI's own from 1.6. Four, as the CLI lists them: `default` (asks before edits and commands), `accept-edits`, `auto` (edits and safe commands go ahead, the rest asks; personal accounts only) and `plan`. The pills are lists for it as for Codex, a session not started keeping its mode for itself and its model and effort for every new one (`agy_next`, in `ui.json`). ⇧Tab steps down the list and round again, as the CLI's own does; none of the four lets everything through, which only `--dangerously-skip-permissions` does and which is never passed. A change is told to the model with the next prompt (`<USER_SETTINGS_CHANGE>`), so the transcript is behind the pill until then, as Claude Code's is. The model's list begins with the one its `settings.json` names, which a pick in any session changes (`antigravity::own_model`).

## Pi's levels

Pi has no modes, so a session of it, or of a harness built on it, has no mode pill and Settings no Permission mode line. Its effort is the thinking level, `off` to `max`, each model offering its own. ⇧Tab steps down the levels and round again, as Pi's own does. A session not started keeps its model and level for when it is (`pi_next`, in `ui.json`, a harness each). `/model` in a session is for that session: Pi's default for new ones is changed on Pi's own screen. The same model can come from two providers, one billed by key and one a plan's, so a model is kept as `<provider>/<id>` and the list says the provider on each where there are several.

## The three pills

`composer_pill`: an icon and the value, no tooltip, caret or list. Where the three do not fit the composer's row with their words, they fold to round buttons, the icon alone, the mode's and the effort's in their choice's color, and a hover names the choice (`pills_fold`). What decides is the row's width against the words' widths, measured as they are drawn and laid out whole even while folded, so folding never changes the answer and the pills do not go back and forth. The words narrow and fade and the ends and gap close on one clock, and they open the same way once there is room. This replaced raising the conversation's least width to fit the pills, which still let the send button out of the card. The toolkit draws a custom button color at a fifth of its strength, so the resting gray is the muted ink thinned. The pointer over a pill asks for the arrow for the whole window (`arrow_over`, `set_window_cursor_style`), which wins over any element's cursor: it flickered to the text cursor there, and what asked for that was not found.

`Workbench::pill_clicked`:

- No session yet (a session begun with nothing sent): the three pills are lists. A pick of a mode is that session's; a pick of a model or an effort is what every new session of that agent starts in. Settings, Agents, has the same lists for one agent at a time, the mode's being the default, whichever agent the composer is on (`new_options`): a segmented control of the agents' marks at the right of the section's title chooses, and the agent is named over its rows. Claude Code's are in `config.json` (`driver.default_mode`, `default_model`, `default_effort`), the others' in `ui.json` (`codex_next`, `agy_next`, `pi_next`). A hidden terminal is started with `--permission-mode`, `--model` and `--effort`; the headless driver takes the first two as options and the effort as its first `/effort` turn. An effort's list there begins with "Default", which asks for none and leaves the agent its own level: the one row on any list that is ours, since nothing else undoes a pick. A level the model chosen does not take is dropped when the model changes. A pill with no list to show (the agent not asked yet) opens Settings.
- Mode: a list, as the other two are, each mode in its pill's color. Claude Code lists more modes than its ⇧Tab reaches (`dontAsk` is set by a flag or a setting only, and which of the rest are in the round goes by the session), and nothing says which. So the round is learned from the key itself (`learn_cycle`): the modes it lands on in a row, closed when one comes up a second time, kept in `ui.json` (`mode_cycle`). Once a round is known, the list on a session whose mode the key moves offers that round and the mode it is in; until then, every mode listed. No mode's name is written here for this. The mode has no command and no picker of Claude Code's own; its key bindings offer only `chat:cycleMode`. So a pick with a terminal behind the session is a walk (`walk_mode`, `walk_on`): ⇧Tab once, and each time the screen is read and names a new mode that is not the one picked, once more. It ends on the mode picked; back where it began, which means this session's ⇧Tab does not reach that mode, and the row says so; or when the screen stays unread after a press (`walk_look` looks again a bounded number of times). The modes passed through are not said in the conversation. The person's own ⇧Tab ends a walk. With a headless driver behind the session a pick is the driver's to set. ⇧Tab in the composer is still one step (`cycle_mode`).
- Model, effort: a list each, opening up from its pill (`pick_pill`, `PickMenu`, the one the settings window's fields have): the agent's own choices with its line on each, an effort in its color, the current one ticked. A row under the pointer and the current one are a wash of the ink in the dark appearance, whose own hover color is a shade off the card and was not seen. It stays by its pill (`docs/window.md`, What drops from a button stays by it), its left edge on the pill's and moved in from the window's edge by as much as it does not fit there, by its own width as last drawn (`pick_w`); a list ending on the pill's right edge hung out over the files panel from a folded pill and comes and goes in motion (`docs/window.md`, Motion). A pick is `pill_picked`: the agent's command with the value, `/model <key>` or `/effort <key>`, through `run_in_terminal`, which starts the hidden terminal first when the session has none; with a headless driver behind the session it is the driver's to set. The pill follows when the status line names the new value. What the command asks after is the terminal's, on its card: on a warm cache `/model fable` asks "Switch model?". Reading that question onto the dialog card was tried and dropped: Claude Code says it is waiting before the question is on its screen, the screen passes through states that are neither prompt nor question, and the terminal card came up first each time. A typed `/effort <level>` or `/model <name>` is saved as the default for new sessions, as Enter in the picker is (2.1.293). Not offered, since the command has no word for them: keeping a choice to the session only (the picker's `s`), and the effort picker's Ultracode switch; `/effort` and `/model` typed bare in the composer still open Claude Code's own picker on the card, and a model with no list of levels falls back to it (`pick_in_terminal`). What Claude Code asks back ("Switch model?", a yes or no) is on the question's card; only a picker is on the terminal's (`watch_terminal`).

`cycle_mode` is also ⇧Tab in the composer (the wrapper captures the textarea's `OutdentInline`). With a terminal behind the session it is `step_mode`: `sys::key_in_terminal` with `TerminalKey::ShiftTab` once, then two looks in case the status line's run is slow. With no process it is `via_terminal(StepMode)`. A driven session steps down the agent's list through `set_mode`, and so does one begun and not sent to, whose step is a pick for it alone.

`pick_in_terminal(Pill::Mode)` only says "Use ⇧Tab to change the mode"; `set_mode` reaches it when a terminal is behind the session.

Tried and dropped: Claude Code's own picker on the card for every click of the effort or the model pill, which was a terminal to read where a list would do; the mode pill going to the terminal and coming back once the status line went quiet, which landed sometimes and not others.

## via_terminal

The one way in for what only the terminal takes (`TerminalAction`: a pick, a typed command, ⇧Tab, going there).

- In a terminal that has registered: done at once (`do_in_terminal`).
- With none: an idle driver is stopped, a driver mid-reply is refused (`terminal_check`, one writer per transcript), and a terminal is started. That is the hidden one (`Hub::start_terminal`), for Claude Code with `driver.hidden_terminal` on; otherwise the action says it cannot be done, and no terminal of the person's is opened. The action waits in `pending_terminal` and the row under the composer says so.
- Asked again during the wait, the newer action replaces the older and goes on waiting. Done at once, it ran a second time when the wait ended.

`terminal_ready` looks on the clock and whenever the status line runs, for two things: the registry record says `idle`, and the prompt is on the screen, which is the mode's footer under it (`terminal_up`; where the screen cannot be read the registry's word stands). The wait otherwise ends only when the person leaves the session.

`watch_terminal` ends a pick or a typed command: the record was seen `waiting` since the typing and no longer is, or says `idle` as of a time after it (a picker opened and closed between two looks). A record with no status falls back to the status line naming another model or effort. A command in the hidden terminal that opens nothing and starts no turn (`/cost`) changes no status and is not waited on.

With `driver.hidden_terminal` false, or mid-turn in a terminal of the person's, a pick and ⇧Tab are not done from here: the row under the composer says to do it in that terminal (`docs/channels.md`).

## What the pills show

- Model and effort: the status line's word (`terminal_ctx`, from `state/context/<session>.json`), else the driver's or the transcript's. The transcript's effort is the one the last turn ran at, which Claude Code writes on each assistant row (`effort`), or a `/effort` since: a session resumed without `--effort` runs at the settings' level and is sent no `/effort`, and on a remote computer there is no status line of ours, so the pill said Default effort while the turns ran at high.
- Mode: read off the terminal's screen (`sys::terminal_text`; `driver::mode_on_screen` looks in the footer under the prompt for each listed mode by name) when the session is opened and every time the status line runs. Kept in `mode_seen` until a turn starts, whose prompt row carries the mode. One read at a time (`mode_reading`).
- The signal is the status line: the hub watches `state/context/` and sends `HubEvent::Context` for the rewritten file, which a ⇧Tab causes within about a third of a second.
- An IDE's terminal cannot be read, so after a change there the pill says "Mode" until the next turn, not the transcript's old mode.

## A driver

- `Hub::set_driver_mode` and `set_driver_model` answer with what Claude Code holds: a refused switch (bypass without the flag) puts the pill back and says why.
- `set_permission_mode` accepts `auto` and answers `{"mode": "auto"}` but sends no `system/status` frame for it, unlike the other modes (2.1.284), so the reply is what the driver trusts.
- No control request sets the effort (`set_effort` is "Unsupported"). `/effort <level>` as a user turn runs as a local command and is recorded as a `system/local_command` row with `commandRun: {command: "effort", args}`, which `build` reads into `Session::effort`. `Driver::set_effort` sends that turn.

## The line in the conversation

`NoticeVariant::Mode`, `Model` and `Effort`: the pill's icon, the word muted, the value in the foreground, no plate. `NoticeVariant::said` is the line as find, search and the markdown read it.

- `/model` and `/effort` answer with a sentence. `build::setting_said` reads what was set out of it and `RoundBuilder::add_output` puts the line in place of the command's chip. "Kept model as …" leaves no line. Anything else those commands say is shown as it is.
- Claude Code writes nothing at ⇧Tab (2.1.289 only sets a field). It names the mode on the next prompt row and in a `permission-mode` row whenever it writes rows. `RoundBuilder::saw_mode` says a change where the transcript first has it, for a prompt the foot of the round before. The first mode a session names is where it began, not a change.
- Until then the window says it: `Workbench::unwritten_mode` is the mode read off the terminal, or the driver's, when it differs from `Session::mode`.
- One rule for all three: AAABBB reads A, B and ABAB reads A, B, A, B. `RoundBuilder::add_notice` replaces a notice of the same kind when it is the last thing said.
- `mode_touched` keeps every unwritten change of mode with its time. `render_round` sets each before the first item written after it, puts back the lines the transcript folded (`Round::superseded`) and folds again over the whole, so effort, mode, effort is three lines.
- A mode stepped away and back to the transcript's keeps its line: the person changed it.
- Once the next turn writes the mode, the transcript's order is the only one: the mode is recorded with the prompt, after the efforts, which fold again.

Other notices: all in the window's face, not the reply's serif; a command's output is quiet text behind a rule; compaction and errors keep a tinted plate.

## Probing

- `EMAKI_GO=pill:mode` clicks the mode pill; `pill:model` and `pill:effort` open Claude Code's own picker on the card. `EMAKI_GO=pickmode:<key>` picks a mode from the list (on a terminal session, the walk; on one not started, for it alone). `EMAKI_GO=pick:effort`, `pick:model` or `pick:default-mode` (with `EMAKI_SETTINGS=agents`) opens that pill's list and `pick:off` closes it; `effort:<key>` or `model:<key>` picks from it. `dialogdemo` holds a sample question on the dialog card and `dialogdemo:off` takes it off; `termdemo` draws the terminal card on a sample "Switch model?".
- `open` hands a newly launched terminal app the opener's environment, so a probe copy with `CLAUDE_CONFIG_DIR` at a scratch tree starts a terminal whose Claude Code is not logged in. Have the terminal app running first.
