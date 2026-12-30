<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/readme-dark.gif"><img src=".github/readme.gif" alt="An IDE's window, the agent chat squeezed into a pane at its edge, turns into Emaki's: the chat takes the middle and the sessions sit under their projects in the sidebar. Then the files panel opens with a file drawn as it reads, the terminal opens at the right, the outline slides out of the left margin, and the agent's own CLI takes the chat's place, each named in a list with its keys." width="100%"></picture></p>

# Emaki 絵巻

*The agentic development environment.*

[Website](https://emaki.lol) · [Docs](https://emaki.lol/docs/) · [Download](https://github.com/alkaline-software/emaki/releases/latest) · [Changelog](CHANGELOG.md)

IDEs are made for hand crafting. In agentic workflows the chat does most of the work, yet the editor still takes the middle of the screen and the chat gets a narrow pane at the edge. Emaki turns this around: the agent chat takes the main space, the sidebar groups your sessions under their projects, and the files, the outline and two terminals stay hidden until you need them.

Emaki works with Claude Code, Codex, Google's Antigravity CLI and [Pi](https://pi.dev), on macOS, Windows and Linux, and with any agent of your own built on Pi. It keeps every session on your computer: Claude Code deletes its transcripts after 30 days, so Emaki copies each one, byte for byte, before anything else touches it. Usage adds up the tokens of every session and project, and what they would cost at API prices.

The files panel writes in Word, Excel, PowerPoint, markdown and code and marks up PDFs, with every tool of [Sekai](https://github.com/alkaline-software/sekai), the studio's app for files.

## Get Started

1. [Download Emaki](https://github.com/alkaline-software/emaki/releases/latest) for your system.
2. Install [Claude Code](https://docs.claude.com/en/docs/claude-code), [Codex](https://developers.openai.com/codex/cli), the [Antigravity CLI](https://antigravity.google/docs/cli) or [Pi](https://pi.dev/docs/latest). The Agents page (⌘E) walks you through it.
3. Optionally, install [Git](https://git-scm.com/downloads) and the [GitHub CLI](https://cli.github.com) to commit, branch and push from Emaki.

The [docs](https://emaki.lol/docs/) cover each part of the window, the settings and the keys.

## Acknowledgments

Emaki is built on the work of others. Our thanks to the people behind:

- **[GPUI](https://github.com/zed-industries/gpui)** by Zed Industries, which draws every window, and **[GPUI Kit](https://github.com/longbridge/gpui-kit)** by Longbridge, the controls in it. Emaki carries copies of both with changes of its own, and an answer in the chat is drawn by one made from GPUI Kit's text view.
- **[Kaku](https://github.com/tw93/kaku)** by Tw93, for the look of the terminals, and **[vt100](https://github.com/doy/vt100-rust)** by Jesse Luehrs and **[portable-pty](https://github.com/wezterm/wezterm)** by Wez Furlong, which run them.
- **[WordCraft](https://github.com/storytold/wordcraft)**, **[GridCraft](https://github.com/storytold/gridcraft)** and **[DeckCraft](https://github.com/storytold/deckcraft)** by storytold, the engines under Word, Excel and PowerPoint files, and **[Ely Office](https://office.elygpui.com)** by Yang Zhang, for how a slide show takes the screen.
- **[hayro](https://github.com/LaurenzV/hayro)** and **[krilla](https://github.com/LaurenzV/krilla)** by Laurenz Stampfl, which read and write PDFs, and **[Darkline](https://github.com/anomalyco/darkline)** by Anomaly, for much of how the PDF reader lays out and darkens a page.
- **[Typst](https://github.com/typst/typst)** and **[MiTeX](https://github.com/mitex-rs/mitex)**, which set formulas and pages, and **[Blitz](https://github.com/dioxuslabs/blitz)** by Dioxus Labs with **[Stylo](https://github.com/servo/stylo)** by Servo, which lay out web pages.
- **[pulldown-cmark](https://github.com/raphlinus/pulldown-cmark)** and **[markdown-rs](https://github.com/wooorm/markdown-rs)**, which read markdown, **[Tree-sitter](https://github.com/tree-sitter/tree-sitter)** and **[Helix](https://github.com/helix-editor/helix)**, for code in its colors, and **[Air](https://github.com/posit-dev/air)** by Posit and **[dprint](https://github.com/dprint/dprint)**, which tidy it.
- **[Harper](https://github.com/automattic/harper)** by Automattic, for grammar, and **[Arrow](https://github.com/apache/arrow-rs)** by Apache, for tables of data.
- **[Open Metric Fonts](https://github.com/open-metric-fonts/open-metric-fonts)**, **[Carlito](https://github.com/googlefonts/carlito)** and **[Caladea](https://github.com/huertatipografica/Caladea)**, the fonts that stand in for Office's.
- **[Kubai Icons](https://icons.kubai.design)**, the icons, with ours drawn in their hand, and **[Catppuccin's icons for VS Code](https://github.com/catppuccin/vscode-icons)**, for which file wears which; **[Tabler Icons](https://tabler.io/icons)**, **[Simple Icons](https://simpleicons.org)** and **[Nerd Fonts](https://www.nerdfonts.com)**, for marks and signs.
- **[Velopack](https://github.com/velopack/velopack)**, which brings the updates on Windows and Linux.

Where each is used, with its license, is in [the attribution](docs/attribution.md) and [the notices](crates/emaki-app/assets/licenses.txt).

## License

MIT licensed. What it is made with is in [the notices](crates/emaki-app/assets/licenses.txt), which the app shows too (Settings, About, Licenses).

## Good to know

We do our best to keep your files safe and correct. Keep a copy of anything important; you use Emaki at your own risk.

Microsoft, Word, Excel and PowerPoint are trademarks of the Microsoft group of companies. Emaki is an independent app and is not affiliated with Microsoft.
