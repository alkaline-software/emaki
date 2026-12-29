//! Configuration: defaults, `~/.alkaline/emaki/config.json`, environment overrides.
//! Loading never fails; a malformed file falls back to the defaults.

use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Markdown {
    pub enabled: bool,
    /// full | summary | none
    pub tools: String,
    pub thinking: bool,
    pub max_output_chars: usize,
    pub max_input_chars: usize,
}

impl Default for Markdown {
    fn default() -> Self {
        Self { enabled: true, tools: "full".into(), thinking: true, max_output_chars: 4000, max_input_chars: 4000 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Driver {
    pub enabled: bool,
    pub idle_min: u64,
    /// What a new Claude Code session begins in, chosen in Settings.
    /// "" = none chosen: its automatic mode (`options::begins_in`).
    pub default_mode: String,
    /// "" = the account default.
    pub default_model: String,
    /// "" = Claude Code's own level.
    pub default_effort: String,
    pub allow_bypass: bool,
    /// Where `claude` is, when `PATH` and the installers' folders do not
    /// say. "" = search.
    pub claude_path: String,
    /// A session the window starts or continues runs as an interactive
    /// Claude Code on a terminal of Emaki's own, with no window (`pty`).
    /// Off, it is the headless `claude -p` child it was before.
    pub hidden_terminal: bool,
}

impl Default for Driver {
    fn default() -> Self {
        Self { enabled: true, idle_min: 30, default_mode: String::new(), default_model: String::new(), default_effort: String::new(), allow_bypass: false, claude_path: String::new(), hidden_terminal: true }
    }
}

/// What the window looks like. Every field has a spelled-out default so a
/// hand-edited `config.json` with one of them missing still loads.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// The conversation's typeface: `serif` (Anthropic Serif) or `sans`
    /// (Anthropic Sans).
    pub chat_font: String,
    /// The face Chinese, Japanese and Korean are set in behind it:
    /// `auto` (a serif's behind a serif, a sans serif's behind the rest),
    /// `noto-serif-sc`, `noto-sans-sc`, `wenkai` or `custom`
    /// (`cjk_custom`). `tsanger`, from before, is taken as the custom
    /// face it named where that is installed, and as `auto` elsewhere.
    pub cjk_font: String,
    /// The faces of the system's the person chose, by family, for
    /// `chat_font` and `cjk_font` `custom`; empty until one is chosen.
    pub chat_custom: String,
    pub cjk_custom: String,
    /// The one style of each of those families chosen, by its PostScript
    /// name (`TsangerJinKai02-W03`); empty for the family as it is.
    pub chat_custom_style: String,
    pub cjk_custom_style: String,
    /// The faces chosen in those rows before `custom` was, which a custom
    /// face put away goes back to; empty for the row's first.
    pub chat_preset: String,
    pub cjk_preset: String,
    /// How large text is set: `small`, `medium` or `large`, each a set of
    /// sizes (`TextSizes::preset`), or `custom`, the sizes in `sizes`.
    pub chat_size: String,
    /// The person's own sizes, kept while a preset is chosen and back when
    /// Custom is; none until Custom was first chosen.
    pub sizes: Option<TextSizes>,
    /// The key that sends a message: `cmd-enter` (Ctrl off a Mac) or
    /// `enter`. Shift with Enter is a new line either way.
    pub send_key: String,
    /// `system` follows the OS; `light` and `dark` pin one look.
    pub appearance: String,
    /// The accent color, by name; see `ACCENTS`.
    pub accent: String,
    /// Ask GitHub for the newest release once a day and say so in the
    /// settings panel when there is one; Emaki itself is not installed
    /// unasked. The agents that do not update themselves are asked for
    /// too, and updated where that disturbs nothing
    /// (`agents::updates_unasked`).
    pub check_updates: bool,
    /// What the window called the person before the studio's apps shared
    /// one (`you_taken`).
    pub user_name: String,
    /// Their picture then, a file in this app's own folder.
    pub avatar: String,
    /// Whether `user_name` and `avatar` were handed to the studio's person
    /// (`you.rs`), who every app of it shows. The two stay as they were for an
    /// older Emaki beside this one, which still reads them; nothing here does.
    pub you_taken: bool,
    /// A sentence typed in the composer starts with a capital.
    pub auto_capitalize: bool,
    /// Spelling and grammar are marked in the composer.
    pub check_writing: bool,
    /// The composer draws its markdown as it is typed: strong words
    /// heavy, code on a plate, the marks left in.
    pub live_markdown: bool,
    /// The language they are checked in: `auto`, told from the text, or one of
    /// `check::LANGUAGES`.
    #[serde(default)]
    pub check_language: String,
    /// The same as it was kept until there was `auto`. Read once (`Config::load`)
    /// and written no more.
    #[serde(skip_serializing)]
    writing_language: Option<String>,
    /// A file saved from the file's pane is put in its language's form
    /// first, where the language has a formatter (`format`: R, by Air).
    /// Kept under a name of its own in the file: `format_on_save` was
    /// the switch when it formatted R alone and began on, and a file
    /// that still says so is not asked whether ten languages should be.
    #[serde(rename = "format_saved_files")]
    pub format_on_save: bool,
    /// The languages a save formats, by `format::LANGS`' keys, while
    /// `format_on_save` is on.
    pub format_langs: Vec<String>,
    /// The outline panel lists a conversation's rounds. Off, the panel
    /// says so.
    pub outline: bool,
    /// A small model on the person's account labels the outline's rounds
    /// by what came of each, and summarizes a session when asked. Off, no
    /// call is made and nothing it wrote before is shown.
    pub outline_summaries: bool,
    /// What comes next is suggested as a person writes in a file, by a
    /// small model on their account: `claude`'s or `codex`'s. Off until it
    /// is turned on, since the words around the caret go to its maker.
    pub suggest: bool,
    pub suggest_from: String,
    /// Three or more tool calls in a row fold into one row of the
    /// conversation that opens; off, each call is a card of its own.
    pub fold_runs: bool,
    /// The display stays on while a session works (the sidebar's blue
    /// dot), as a video playing keeps it on. Off by default.
    pub keep_display_on: bool,
    /// A notification of the system's when a session of Emaki's own is done or
    /// needs the person while another app is in front. Off until it is turned
    /// on, since the system asks the person for its leave then.
    pub notify: bool,
    /// How many such sessions there are, on the Dock icon.
    pub dock_count: bool,
    /// How a file that shows two ways opens at each launch: `rendered`
    /// (as it reads) or `raw` (as it is written, in the editor).
    pub file_view: String,
    /// Where this computer's folders and files are chosen (Open a
    /// Project, Attach, the picture): `builtin`, Emaki's own panel, or
    /// `system`, the system's dialog. A remote's are always chosen in
    /// Emaki's own, which is the only one that can show them.
    pub file_browser: String,
    /// The window's language: `system`, or a code of the app's
    /// `i18n::CHOICES`. On a Mac the app's own `AppleLanguages` is what
    /// counts, and this follows it.
    pub language: String,
    /// The side of the conversation the files panel stands at, `left` or
    /// `right`; the terminal panel stands at the other.
    pub files_side: String,
    /// The margin of the conversation the outline is in, `left` or
    /// `right`; the layout switch is in the other.
    pub outline_side: String,
    /// What opens the outline and changes the layout beside their keys:
    /// `handles` (the margins' seams), `buttons` (at the ends of the path's
    /// band) or `hidden`, neither.
    pub margin_controls: String,
    /// The keys chosen for the window's commands in place of their own,
    /// by the command (`shortcuts.rs` in the app), each as gpui writes
    /// a keystroke (`cmd-shift-s`). A command not named has its own.
    pub shortcuts: std::collections::BTreeMap<String, String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self { chat_font: "source-serif".into(), cjk_font: "auto".into(), chat_custom: String::new(), cjk_custom: String::new(), chat_custom_style: String::new(), cjk_custom_style: String::new(), chat_preset: String::new(), cjk_preset: String::new(), chat_size: "medium".into(), sizes: None, send_key: "cmd-enter".into(), appearance: "system".into(), accent: "periwinkle".into(), check_updates: true, user_name: String::new(), avatar: String::new(), you_taken: false, auto_capitalize: true, check_writing: true, live_markdown: true, check_language: crate::check::AUTO.0.into(), writing_language: None, format_on_save: false, format_langs: crate::format::all_keys(), outline: true, outline_summaries: true, suggest: false, suggest_from: "claude".into(), fold_runs: true, keep_display_on: false, notify: false, dock_count: true, file_view: "rendered".into(), file_browser: "builtin".into(), language: "system".into(), files_side: "left".into(), outline_side: "left".into(), margin_controls: "handles".into(), shortcuts: Default::default() }
    }
}

/// How large text is set in each place it is read or written, in points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextSizes {
    /// The conversation: a reply at this size, a prompt half a point under.
    pub conversation: f32,
    /// What is typed in the composer.
    pub composer: f32,
    /// A file as it reads in the file's pane: markdown, a document, a
    /// notebook, a page.
    pub preview: f32,
    /// A file as it is written, in the file's editor.
    pub editor: f32,
    /// The shell terminal and the agent terminal.
    pub terminal: f32,
}

impl Default for TextSizes {
    fn default() -> Self {
        Self::MEDIUM
    }
}

impl TextSizes {
    /// The default. The conversation at the Claude desktop app's own body
    /// size (its stylesheet's `font-claude-response-body`: 16px, line
    /// height 1.5); what is written and read beside it a step under, so
    /// the conversation leads; code and the terminal at the size a Mac's
    /// editors set monospace. Every preset's sizes are whole points.
    pub const MEDIUM: Self = Self { conversation: 16., composer: 15., preview: 15., editor: 13., terminal: 13. };
    pub const SMALL: Self = Self { conversation: 15., composer: 13., preview: 14., editor: 12., terminal: 12. };
    pub const LARGE: Self = Self { conversation: 18., composer: 16., preview: 17., editor: 15., terminal: 15. };
    /// What a size may be set to.
    pub const LEAST: f32 = 9.;
    pub const MOST: f32 = 32.;

    /// A step up or down from `value`: a whole point, to the next whole
    /// one from a size typed with a tenth.
    pub fn step(value: f32, up: bool) -> f32 {
        let to = if up { value.floor() + 1. } else { value.ceil() - 1. };
        to.clamp(Self::LEAST, Self::MOST)
    }

    /// A size as typed: one decimal at most, in range.
    pub fn typed(value: f32) -> f32 {
        ((value * 10.).round() / 10.).clamp(Self::LEAST, Self::MOST)
    }

    /// The set a preset's name stands for.
    pub fn preset(name: &str) -> Option<Self> {
        match name {
            "small" => Some(Self::SMALL),
            "medium" => Some(Self::MEDIUM),
            "large" => Some(Self::LARGE),
            _ => None,
        }
    }

    /// The preset these sizes are, if they are one.
    pub fn preset_name(&self) -> Option<&'static str> {
        ["small", "medium", "large"].into_iter().find(|n| Self::preset(n).as_ref() == Some(self))
    }

    /// Each size to a tenth, between the least and the most: a size
    /// written by hand in `config.json` reads as one the settings can set.
    pub fn clamped(self) -> Self {
        let c = Self::typed;
        Self { conversation: c(self.conversation), composer: c(self.composer), preview: c(self.preview), editor: c(self.editor), terminal: c(self.terminal) }
    }
}

impl AppConfig {
    /// As the app runs with it, whichever version wrote it. American English stood
    /// in a file from before `auto` with nobody having chosen it.
    fn settle(&mut self) {
        let was = self.writing_language.take();
        self.check_language = match self.check_language.as_str() {
            "" => was.map_or(crate::check::AUTO.0, |was| crate::check::choice_before(&was)),
            now => crate::check::choice(now),
        }
        .into();
    }

    /// The sizes text is set at: the preset's, or each place's own.
    pub fn text_sizes(&self) -> TextSizes {
        TextSizes::preset(&self.chat_size).unwrap_or_else(|| self.sizes.unwrap_or(TextSizes::MEDIUM).clamped())
    }

    /// The reply's size, the prompt half a point under.
    pub fn chat_px(&self) -> f32 {
        self.text_sizes().conversation
    }
}

/// The terminal beside a conversation: how it looks and what its pointer
/// does. The look is Kaku's, with the middle step of each size.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Terminal {
    /// `match` follows the window's appearance; `dark` and `light` keep
    /// Kaku Dark or Kaku Light whatever the window is.
    pub theme: String,
    /// The monospace face, every one in the window: `jetbrains`,
    /// `geist-mono`, `monaco` (`plex-mono` off a Mac), `maple`, or
    /// `custom`, the system's face named in `font_custom`.
    pub font: String,
    pub font_custom: String,
    /// Its one style chosen (`AppConfig::chat_custom_style`).
    pub font_custom_style: String,
    /// The face chosen before `custom` was (`AppConfig::chat_preset`).
    pub font_preset: String,
    /// The letters' size: the settings offer 12, 13 and 15.
    pub size: f32,
    /// A row's height over the font's own line: `tight` (1), `normal`
    /// (1.15) or `roomy` (Kaku's 1.28).
    pub spacing: String,
    /// The room around the screen: `compact`, `medium` or `roomy` (Kaku's).
    pub padding: String,
    /// `bar`, `block` or `underline`.
    pub cursor: String,
    pub cursor_blink: bool,
    /// Whether the face may join letters ("->" as an arrow).
    pub ligatures: bool,
    /// A selection is copied when the button is let go.
    pub copy_on_select: bool,
}

impl Default for Terminal {
    fn default() -> Self {
        Self { theme: "match".into(), font: "jetbrains".into(), font_custom: String::new(), font_custom_style: String::new(), font_preset: String::new(), size: 13., spacing: "normal".into(), padding: "medium".into(), cursor: "bar".into(), cursor_blink: true, ligatures: false, copy_on_select: true }
    }
}

impl Terminal {
    /// What `spacing` multiplies the font's own line by.
    pub fn line_scale(&self) -> f32 {
        match self.spacing.as_str() {
            "tight" => 1.0,
            "roomy" => 1.28,
            _ => 1.15,
        }
    }
}

/// Margin explanations of opaque tool calls, asked of a small model
/// through the `claude` binary. See `explain.rs`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Explain {
    /// The switch in Settings, Conversation: off, no call is explained by
    /// a model, and tool cards have no Explain button.
    pub enabled: bool,
    /// The model a Claude Code session's explanations and outline are
    /// written by. Empty, or the old default, is the agent's fast one
    /// (`explain::helper_model`).
    pub model: String,
    /// The same for a Codex session.
    pub codex_model: String,
    /// The Antigravity CLI's, which only the suggestions in a file are
    /// asked of.
    pub antigravity_model: String,
    /// `off`, `permission` (calls waiting on a card) or `all` (every new
    /// call in the conversation showing).
    pub scope: String,
    /// A call shorter than this, with no opaque shape in it, is left alone.
    pub min_chars: usize,
    pub timeout_s: u64,
    /// Tools whose canned line is always enough.
    pub canned_tools: Vec<String>,
}

impl Default for Explain {
    fn default() -> Self {
        Self {
            enabled: true,
            model: String::new(),
            codex_model: String::new(),
            antigravity_model: String::new(),
            scope: "permission".into(),
            min_chars: 60,
            timeout_s: 25,
            canned_tools: ["Read", "Glob", "Grep", "NotebookRead", "TodoWrite", "TaskCreate", "TaskUpdate", "TaskList", "TaskGet"].iter().map(|s| s.to_string()).collect(),
        }
    }
}

/// Claude Code's model for the window's own asking when none is chosen,
/// while Claude Code still lists it.
pub use copilot::FAST_CLAUDE;

impl Explain {
    /// Whether any call may reach a model at all.
    pub fn active(&self) -> bool {
        self.enabled && self.scope != "off"
    }

    /// The model chosen for `agent`'s sessions, or empty for the agent's
    /// fast one. Haiku 4.5 was written into every settings file as the
    /// default before there was a choice, so it reads as none chosen.
    pub fn chosen(&self, agent: crate::model::AgentId) -> &str {
        match agent {
            crate::model::AgentId::Codex => self.codex_model.as_str(),
            crate::model::AgentId::Antigravity => self.antigravity_model.as_str(),
            crate::model::AgentId::Pi(_) => "",
            crate::model::AgentId::ClaudeCode if matches!(self.model.as_str(), "claude-haiku-4-5" | FAST_CLAUDE) => "",
            crate::model::AgentId::ClaudeCode => self.model.as_str(),
        }
    }

}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Redact {
    pub enabled: bool,
    pub extra_patterns: Vec<String>,
}

impl Default for Redact {
    fn default() -> Self {
        Self { enabled: true, extra_patterns: Vec::new() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub markdown: Markdown,
    pub driver: Driver,
    pub redact: Redact,
    pub explain: Explain,
    pub app: AppConfig,
    pub terminal: Terminal,
    /// How often the app rescans the session index, in milliseconds.
    pub scan_interval_ms: u64,
    /// Sessions idle longer than this are not polled (they can still be opened).
    pub active_window_min: u64,
    /// Agents to scan. Empty means every agent with data on this machine.
    pub agents: Vec<String>,
    /// The harnesses built on Pi the person added (`harness`).
    pub harnesses: Vec<crate::harness::Entry>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            markdown: Markdown::default(),
            driver: Driver::default(),
            redact: Redact::default(),
            explain: Explain::default(),
            app: AppConfig::default(),
            terminal: Terminal::default(),
            scan_interval_ms: 4000,
            active_window_min: 180,
            agents: Vec::new(),
            harnesses: Vec::new(),
        }
    }
}

impl Config {
    fn on_disk() -> Config {
        let mut cfg: Config = paths::read_as(&paths::config_file());
        cfg.app.settle();
        cfg
    }

    pub fn load() -> Config {
        let mut cfg = Config::on_disk();
        // A picture kept in the data folder before it moved is in the
        // moved folder now.
        cfg.app.avatar = paths::relocate_legacy(&cfg.app.avatar);
        if let Ok(v) = std::env::var("EMAKI_DRIVER_MODE") {
            if !v.is_empty() {
                cfg.driver.default_mode = v;
            }
        }
        if let Ok(v) = std::env::var("EMAKI_DRIVER_MODEL") {
            if !v.is_empty() {
                cfg.driver.default_model = v;
            }
        }
        cfg
    }

    pub fn save(&self) -> std::io::Result<()> {
        paths::ensure_dirs()?;
        paths::write_json(&paths::config_file(), &serde_json::to_value(self)?)
    }

    /// Change the file on disk without writing back the environment
    /// overrides `load` applies to what it returns.
    pub fn edit(change: impl FnOnce(&mut Config)) -> std::io::Result<()> {
        let mut on_disk = Config::on_disk();
        change(&mut on_disk);
        on_disk.save()
    }
}

#[cfg(test)]
mod tests {
    use super::AppConfig;

    #[test]
    fn a_language_nobody_chose_is_told_from_the_text() {
        let read = |json: &str| {
            let mut app: AppConfig = serde_json::from_str(json).unwrap();
            app.settle();
            app
        };
        let of = |json: &str| read(json).check_language;
        assert_eq!((of("{}"), of(r#"{"writing_language":"en-US"}"#), of(r#"{"writing_language":"fr"}"#)), ("auto".into(), "auto".into(), "fr".into()));
        // Chosen since, American English stays, and what is not known does not.
        assert_eq!((of(r#"{"writing_language":"fr","check_language":"en-US"}"#), of(r#"{"check_language":"tlh"}"#)), ("en-US".into(), "auto".into()));
        let written = serde_json::to_string(&read(r#"{"writing_language":"fr"}"#)).unwrap();
        assert!(!written.contains("writing_language") && of(&written) == "fr");
    }
}
