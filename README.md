<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/readme-dark.gif"><img src=".github/readme.gif" alt="An IDE's window, the agent chat squeezed into a pane at its edge, turns into Emaki's: the chat takes the middle and the sessions sit under their projects in the sidebar. Then the files panel opens with a file drawn as it reads, the terminal opens at the right, the outline slides out of the left margin, and the agent's own CLI takes the chat's place, each named in a list with its keys." width="100%"></picture></p>

# Emaki 絵巻

*The agentic development environment.*

[Website](https://emaki.lol) · [Docs](https://emaki.lol/docs/) · [Download](https://github.com/alkaline-software/emaki/releases/latest) · [Changelog](CHANGELOG.md)

IDEs are made for hand crafting. In agentic workflows the chat does most of the work, yet the editor still takes the middle of the screen and the chat gets a narrow pane at the edge. Emaki turns this around: the agent chat takes the main space, the sidebar groups your sessions under their projects, and the files, the outline and two terminals stay hidden until you need them.

Emaki works with Claude Code, Codex, Google's Antigravity CLI and [Pi](https://pi.dev), on macOS, Windows and Linux, and with any agent of your own built on Pi. It keeps every session on your computer: Claude Code deletes its transcripts after 30 days, so Emaki copies each one, byte for byte, before anything else touches it.

## Get Started

1. [Download Emaki](https://github.com/alkaline-software/emaki/releases/latest) for your system.
2. Install [Claude Code](https://docs.claude.com/en/docs/claude-code), [Codex](https://developers.openai.com/codex/cli), the [Antigravity CLI](https://antigravity.google/docs/cli) or [Pi](https://pi.dev/docs/latest). The Agents page (⌘E) walks you through it.
3. Optionally, install [Git](https://git-scm.com/downloads) and the [GitHub CLI](https://cli.github.com) to commit, branch and push from Emaki.

The [docs](https://emaki.lol/docs/) cover each part of the window, the settings and the keys.

## License

MIT licensed. What it is made with is in [the notices](crates/emaki-app/assets/licenses.txt), which the app shows too (Settings, About, Licenses).

## Good to know

We do our best to keep your files safe and correct. Keep a copy of anything important; you use Emaki at your own risk.

Microsoft, Word, Excel and PowerPoint are trademarks of the Microsoft group of companies. Emaki is an independent app and is not affiliated with Microsoft.
