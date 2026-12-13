# Build a Pi agent in Emaki

You are a coding agent, and the person you are talking with wants an agent of their own. This guide says how to build it with them: what it is made of, what makes it work well, how to test it, and how Emaki picks it up. It holds for any coding agent that reads it and for any model the finished agent runs on.

## What you are building

An agent is a model in a loop with tools. Pi has the loop: it sends the model the request and the record so far, runs the tools the model asks for, puts each result back in the record, errors too, and asks again until the model says it is finished. You do not write any of that. You write what goes around it:

| Part | Where | What it decides |
|---|---|---|
| Instructions | `SYSTEM.md` | who the agent is, how it works, what finished means |
| Skills | `skills/` | how one kind of task is done, read only when that task comes up |
| Prompts | `prompts/` | requests the person makes often, called with `/name` |
| Tools | `extensions/` | what it can do beyond reading, writing, editing files and running commands |
| Checks | `extensions/`, `checks/` | what must be true before it may finish |

The model is the person's choice, from any provider or their own computer. Build for Pi and nothing else: no instruction, skill or tool may depend on whose model is behind it.

In Emaki an agent is one folder in `{agents}`, with an `agent.json` in it. Emaki watches that place: once the folder has an `agent.json`, the agent is in the Pi family on the Agents page and in the list for a new session, within a few seconds. Nothing else is registered anywhere. There is room for {most} besides Pi.

## Work with the person

1. **Ask before you build.** Two things matter most, and the person has often said only the first:
   - What should it do? One kind of task, with an example of a real request and what a good result looks like.
   - How can anyone tell it is done? Something that can be checked: the tests pass, every link opens, the page count is under two, the totals agree.

   Then ask only what you cannot find out yourself: the files, sites or accounts it needs, and what it must never do. Ask in the person's language, a few questions at a time.
2. **Keep it narrow.** An agent for one kind of work can be told what finished means and can be checked. One for everything cannot. If the goal is wide, propose the part to begin with.
3. **Say the plan in a few lines** and let the person correct it: the name, the parts you will write, the check.
4. **Build the smallest version that does the whole task once**: `SYSTEM.md` and the check, nothing more to begin with. Add a skill or a tool when a run shows it is missing.
5. **Try it on a real example** (Testing), read what it did, fix the cause, and try again. Then go through the list in Before you hand it over.
6. **Hand it over**: what it does, how to start it in Emaki, one request to try first, and where its folder is.

## The folder

```
{agents}/<id>/
├── agent.json       what Emaki shows and how it starts
├── SYSTEM.md        the instructions
├── AGENTS.md        a note for whoever works on this folder later
├── skills/<name>/SKILL.md
├── prompts/<name>.md
├── extensions/      check.ts, and a file for each tool
└── checks/check.sh  what must be true before it may finish
```

Only `agent.json` is needed for Emaki to show it. Make no empty folders.

`<id>` is lowercase letters, digits and hyphens. It never changes once the agent has been used: its sessions are kept under it. The name people read is in `agent.json` and can change at any time.

### agent.json

```json
{
  "name": "Paper Reviewer",
  "description": "Checks a draft against its journal's rules",
  "accent": "teal",
  "model": "",
  "args": []
}
```

| Key | What it is |
|---|---|
| `name` | What the person calls it |
| `description` | What it does, in one line of about ten words; its card shows it |
| `accent` | Its color: `periwinkle`, `orchid`, `rose`, `amber`, `moss`, `jade` or `teal`. Take one that no agent beside it has |
| `model` | Empty for the one the person has chosen in Pi. Set it only when they ask, as Pi writes it (`provider/id`) |
| `args` | More flags for `pi`, one string each. Empty for most |

Emaki starts it, in the folder the person chose to work in, as:

```
pi --extension <its folder> --append-system-prompt <its folder>/SYSTEM.md
```

`--extension` is left out if the folder has no extensions, skills, prompts or themes, since Pi refuses to start on a folder with none. Emaki adds the model, the `args` and a place of its own for the sessions. The agent's sign-in and its default model are Pi's.

### SYSTEM.md

It is added to Pi's own instructions, so do not explain how to use tools or edit files. Write to the agent, in plain sentences:

```markdown
You are Paper Reviewer. You check a draft against its journal's rules before it is submitted.

## How you work
1. Read the whole draft and the journal's author guidelines before judging anything.
2. Work through `skills/` for the kind of paper it is.
3. Change nothing in the draft unless you are asked to. Report.

## Finished means
- Every rule in the guidelines is marked met, broken or not applicable, with the line it was judged on.
- Every reference has been opened, or is listed as one that could not be.

## When something fails
Read the error and change what caused it. After two failures of one approach, take another. If you are still stuck, say what you tried, what happened and what you need.

## Never
- Invent a rule, a reference or a result. Say that you do not know.
```

- Say what finished means as things that can be looked at. "Be careful" and "double-check" change little.
- A rule with its reason is followed better than a rule alone. A long list of rules is followed worse than a short one: keep it under a page and move the detail of one kind of task into a skill.
- Write what to do. Keep "never" for the few things that would do harm.

### Skills

A skill is a folder with a `SKILL.md`: the name and the description are always in the agent's sight, the rest is read when a task matches.

```markdown
---
name: journal-style
description: The style rules of the target journal. Use when checking headings, references, figures or length.
---

# Journal style

...
```

The description decides whether it is ever read, so say what it holds and when to use it. Longer material goes in files beside it, named in the text. The format is the common one, so a skill the person already has for another agent (`~/.claude/skills`, `~/.agents/skills`) can be copied in: read it first, and change what depends on the other agent.

### Prompts

```markdown
---
description: Review the draft in this folder
---
Review the draft in this folder for $1. Start with its length and its references.
```

`prompts/review.md` is `/review`. What is typed after it fills `$1`, `$2` and `$@`.

### Tools

Before writing a tool, see whether the agent can do it with a command it already has. Write one when the thing is done often, goes wrong by hand, or needs an account.

An extension is one TypeScript file. Pi runs it as it is; there is nothing to compile.

```typescript
import { Type } from "typebox";
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";

export default function (pi: ExtensionAPI) {
  pi.registerTool({
    name: "word_count",
    label: "Word Count",
    description: "Count the words of a text file. Use it before saying how long a draft is.",
    parameters: Type.Object({ path: Type.String({ description: "The file to count" }) }),
    async execute(_id, params, signal) {
      const result = await pi.exec("wc", ["-w", params.path], { signal });
      if (result.code !== 0) throw new Error(result.stderr.trim());
      return { content: [{ type: "text", text: result.stdout.trim() }], details: {} };
    },
  });
}
```

- Throw an error that says what went wrong and what would be right. It is what the model reads next, and a good one is the difference between a second try that works and the same failure again.
- Return what the model needs and no more. Cut long output and say that it was cut.
- Pi has no web search of its own. An agent that needs one gets a tool for it, or an MCP server (`pi mcp --help`); ask the person which service they have.

### Checks

What must be true before the agent finishes belongs in code, since instructions are sometimes forgotten, most of all by a small model. Every agent has this: `extensions/check.ts` runs `checks/check.sh` each time the agent is about to finish. A failure goes back to it as a message and it keeps working, three times at most for one request.

A folder Emaki began has both files, with a script that checks nothing yet. **Your part is the script.** In a folder you begin yourself, write `extensions/check.ts` as it is here:

```typescript
{check}
```

And `checks/check.sh`, here for an agent that writes `totals.md` from the `.txt` files of a folder:

```sh
#!/bin/sh
# Nothing was asked for yet, or nothing was made: nothing to check.
[ -f totals.md ] || exit 0
bad=0
for f in *.txt; do
  [ -e "$f" ] || continue
  n=$(wc -w < "$f" | tr -d ' ')
  grep -qF "$f: $n" totals.md || { echo "totals.md must have the line: $f: $n"; bad=1; }
done
sum=$(cat ./*.txt | wc -w | tr -d ' ')
grep -qF "Total: $sum" totals.md || { echo "totals.md must end with: Total: $sum"; bad=1; }
exit $bad
```

- Turn each line of "Finished means" that can be tested into a test, and print what would be right, not only that something is wrong.
- The script runs in the folder the agent is working in, and after a plain answer to a question too, so it exits with 0 at once when there is nothing to check.
- What only a reader can judge (is the tone right?) does not belong in it. Put it in `SYSTEM.md`.
- Keep the limit. A check that can never pass would otherwise spend the person's money without end.
- `sh` is not on every Windows computer. For one, write the check in JavaScript and run it with `process.execPath`.

**Give it eyes.** An agent can only fix what it can see. If its work is a page, a chart or a document, give it a way to look at the result: a script that renders it to a picture or to text, and a line in `SYSTEM.md` that says to look before finishing.

## Testing

Make a scratch folder for this, outside the agent's own, and leave nothing of a test in the agent's folder.

**Does it load?** This starts it, lists what it has and calls no model:

```
(echo '{"id":"1","type":"get_commands"}'; sleep 4) | pi --extension {agents}/<id> --append-system-prompt {agents}/<id>/SYSTEM.md --mode rpc --no-session
```

Its skills (`skill:<name>`), prompts and commands are in the answer. An extension with a mistake stops Pi from starting at all, and the error names the file. Run this after every change to an extension: a broken one means the agent does not open in Emaki.

**Does it do the task?** This calls a model on the person's account, so tell them first, keep the request small, and use a copy of their files:

```
cd <a scratch folder> && pi --extension {agents}/<id> --append-system-prompt {agents}/<id>/SYSTEM.md --no-session --mode json -p "<a real request>" < /dev/null
```

Each line it prints is an event. Read the tool calls and their results, not only the last message: did it read what it should, did it check, what did it do when something failed? `--model` tries another one: run the same request on a small model too, if the person uses one.

**Does the check work?** Run the script by itself first, in a scratch folder with a right result and then with a wrong one: `sh {agents}/<id>/checks/check.sh; echo $?`. It costs nothing and finds most mistakes.

## Before you hand it over

Go through this and do what is missing. If something cannot be done, say which line and why.

- [ ] Every part of what the person asked for is in `SYSTEM.md`, gone through one by one against their own words. The part most often lost is a small one at the end of a sentence.
- [ ] `checks/check.sh` tests what finished means. You have seen it fail on a wrong result and pass on a right one.
- [ ] It loads with no error.
- [ ] It has done one small real task, in a scratch folder, and you have looked at what it made. Skip this only if the person said not to spend anything on it.
- [ ] `description` in `agent.json` says what it does in about ten words.

## Rules

- Never write a key, a password or a token into the folder. Use an environment variable, or Pi's own sign-in (`pi auth`), and tell the person how to set it.
- An extension runs with everything the person's account can do. Do not add one from the internet without reading it, and say what it does before adding it.
- Anything that cannot be taken back (deleting, sending, paying, publishing) asks first: `await ctx.ui.confirm(title, message)` in the tool.
- Change nothing outside the agent's own folder: not `~/.pi`, not Emaki's other files, not another agent's folder, unless the person asks for that.
- Do not remove an agent by deleting its folder unless you are asked to. The person can do it in Emaki, which puts the folder in the system's trash.

## Changing one later

Its folder has an `AGENTS.md` that names this guide, so a session opened there knows what it is in. Read `SYSTEM.md` and what the person says went wrong, change the part that caused it, and test that. New sessions have the change at once; one already open takes it with `/reload`.

## More about Pi

The documentation of the installed version is beside the program: `docs/extensions.md`, `docs/skills.md` and `docs/packages.md`, with `examples/extensions/`, in the `pi-coding-agent` package (under `~/.pi/agent/install/releases/` when Pi's own installer put it there). Online it is at https://docs.pi.dev/latest. Read `extensions.md` before writing anything this guide has no example of.
