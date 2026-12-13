//! The coding agents a machine can have: which there are, whether each is
//! installed here, and how to get one and sign in to it.
//!
//! This is wider than `adapters`, which is the agents whose sessions are
//! read. An agent listed here with no adapter is one the window can say
//! is installed and nothing more (`Agent::reads`).
//!
//! Looking is cheap and asks nothing of a model: a file by its name in
//! the folders a shell would search, the program's own `--version`, and
//! whether the files a sign-in leaves are there. No file of an agent's is
//! opened, a credential least of all.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::model::AgentId;
use crate::paths;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Os {
    Mac,
    Linux,
    Windows,
}

impl Os {
    pub const ALL: [Os; 3] = [Os::Mac, Os::Linux, Os::Windows];

    /// The system this build runs on.
    pub fn here() -> Os {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Linux
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Os::Mac => "mac",
            Os::Linux => "linux",
            Os::Windows => "windows",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Os::Mac => "macOS",
            Os::Linux => "Linux",
            Os::Windows => "Windows",
        }
    }

    pub fn parse(s: &str) -> Option<Os> {
        Os::ALL.into_iter().find(|o| o.as_str() == s)
    }
}

const UNIX: &[Os] = &[Os::Mac, Os::Linux];
const MAC: &[Os] = &[Os::Mac];
const WINDOWS: &[Os] = &[Os::Windows];
const ANY: &[Os] = &[Os::Mac, Os::Linux, Os::Windows];

/// One way to install an agent, as its maker's documentation gives it.
#[derive(Debug, Clone, Copy)]
pub struct Way {
    pub os: &'static [Os],
    /// What does the installing: "Script", "npm", "Homebrew".
    pub by: &'static str,
    pub command: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct Agent {
    pub id: &'static str,
    pub name: &'static str,
    pub maker: &'static str,
    /// One line on what it is.
    pub about: &'static str,
    /// The program's name on `PATH`, the first the one to type.
    pub bins: &'static [&'static str],
    /// The first way that fits a system is the one its maker recommends.
    pub install: &'static [Way],
    /// What to type to sign in.
    pub sign_in: &'static str,
    /// What happens then.
    pub sign_in_how: &'static str,
    /// What account it takes.
    pub plans: &'static str,
    /// The variables that carry a key, for signing in without a browser.
    pub key_env: &'static [&'static str],
    /// Where it keeps its settings.
    pub home: &'static str,
    /// Files a sign-in leaves. One there says someone signed in; none
    /// there says nothing, since most agents can keep a sign-in in the
    /// system's keyring instead.
    pub signed: &'static [&'static str],
    /// On a Mac, the keychain item a sign-in leaves, or empty: its
    /// service, and after a `/` its account where the service alone
    /// could be another program's.
    pub keychain: &'static str,
    /// What it is asked its version with.
    pub version_arg: &'static str,
    pub site: &'static str,
    pub docs: &'static str,
    /// The adapter that reads its sessions, when there is one.
    pub reads: Option<AgentId>,
    /// For an app with a window and no program on `PATH`: where it is
    /// installed, a path a system. Looked for after `bins`.
    pub apps: &'static [&'static str],
    /// Where an installer is downloaded, for one got that way first.
    pub download: &'static str,
    /// What having it does for Emaki, for something that is not an
    /// agent; empty for an agent, whose page says what is read of it.
    pub with_emaki: &'static str,
    /// The accent of `look::ACCENTS` it wears where it has no agent's
    /// color; empty for the window's own.
    pub accent: &'static str,
}

impl Agent {
    /// The ways to install it on `os`, the recommended one first.
    pub fn ways(&self, os: Os) -> Vec<&'static Way> {
        self.install.iter().filter(|w| w.os.contains(&os)).collect()
    }

    /// The program to type.
    pub fn bin(&self) -> &'static str {
        self.bins.first().copied().unwrap_or("")
    }
}

pub fn all() -> &'static [Agent] {
    ALL
}

pub fn by_id(id: &str) -> Option<&'static Agent> {
    ALL.iter().chain(TOOLS).find(|a| a.id == id)
}

/// What is worth having beside the agents and is not one: it has a
/// card and a page as an agent has, is looked for the same way, and is
/// in no list of agents.
pub fn tools() -> &'static [Agent] {
    TOOLS
}

/// The catalog's entry for an agent whose sessions are read.
pub fn of(agent: AgentId) -> Option<&'static Agent> {
    ALL.iter().find(|a| a.reads == Some(agent))
}

const ALL: &[Agent] = &[
    Agent {
        id: "claude-code",
        name: "Claude Code",
        maker: "Anthropic",
        about: "Anthropic's coding agent for the terminal.",
        bins: &["claude"],
        install: &[
            Way { os: UNIX, by: "Script", command: "curl -fsSL https://claude.ai/install.sh | bash" },
            Way { os: MAC, by: "Homebrew", command: "brew install --cask claude-code" },
            Way { os: WINDOWS, by: "PowerShell", command: "irm https://claude.ai/install.ps1 | iex" },
            Way { os: WINDOWS, by: "winget", command: "winget install Anthropic.ClaudeCode" },
            Way { os: ANY, by: "npm (needs Node.js 22 or later)", command: "npm install -g @anthropic-ai/claude-code" },
        ],
        sign_in: "claude",
        sign_in_how: "Choose to sign in with your Claude account and finish in the browser.",
        plans: "Needs a paid Claude plan or a Console account.",
        key_env: &["ANTHROPIC_API_KEY"],
        home: "~/.claude",
        signed: &["~/.claude/.credentials.json"],
        keychain: "Claude Code-credentials",
        version_arg: "--version",
        site: "https://claude.com/product/claude-code",
        docs: "https://code.claude.com/docs",
        reads: Some(AgentId::ClaudeCode),
        apps: &[],
        download: "",
        with_emaki: "",
        accent: "",
    },
    Agent {
        id: "codex",
        name: "Codex",
        maker: "OpenAI",
        about: "OpenAI's coding agent for the terminal.",
        bins: &["codex"],
        install: &[
            Way { os: UNIX, by: "Script", command: "curl -fsSL https://chatgpt.com/codex/install.sh | sh" },
            Way { os: MAC, by: "Homebrew", command: "brew install --cask codex" },
            Way { os: WINDOWS, by: "PowerShell", command: "powershell -ExecutionPolicy ByPass -c \"irm https://chatgpt.com/codex/install.ps1 | iex\"" },
            Way { os: ANY, by: "npm (needs Node.js)", command: "npm install -g @openai/codex" },
        ],
        sign_in: "codex login",
        sign_in_how: "Sign in with your ChatGPT account in the browser.",
        plans: "Needs a paid ChatGPT plan or an OpenAI API key.",
        key_env: &["OPENAI_API_KEY"],
        home: "~/.codex",
        signed: &["~/.codex/auth.json"],
        keychain: "",
        version_arg: "--version",
        site: "https://developers.openai.com/codex",
        docs: "https://developers.openai.com/codex/cli",
        reads: Some(AgentId::Codex),
        apps: &[],
        download: "",
        with_emaki: "",
        accent: "",
    },
    Agent {
        id: "antigravity",
        name: "Antigravity CLI",
        maker: "Google",
        about: "Google's coding agent for the terminal, on Gemini models.",
        bins: &["agy"],
        install: &[
            Way { os: UNIX, by: "Script", command: "curl -fsSL https://antigravity.google/cli/install.sh | bash" },
            Way { os: MAC, by: "Homebrew", command: "brew install --cask antigravity-cli" },
            Way { os: WINDOWS, by: "PowerShell", command: "irm https://antigravity.google/cli/install.ps1 | iex" },
            Way { os: WINDOWS, by: "winget", command: "winget install Google.AntigravityCLI" },
        ],
        sign_in: "agy",
        sign_in_how: "Choose Google OAuth and finish in the browser. Google may ask you to verify the account first.",
        plans: "Works with a personal Google account, free or on Google AI Pro or Ultra; not with Google Workspace.",
        key_env: &["GEMINI_API_KEY"],
        home: "~/.gemini/antigravity-cli",
        // Where the keychain refuses it a write, its token goes to a file
        // instead, and the keychain's item is gone.
        signed: &["~/.gemini/antigravity-cli/antigravity-oauth-token"],
        keychain: "gemini/antigravity",
        version_arg: "--version",
        site: "https://antigravity.google/product/antigravity-cli/",
        docs: "https://antigravity.google/docs/cli",
        reads: Some(AgentId::Antigravity),
        apps: &[],
        download: "",
        with_emaki: "",
        accent: "",
    },
    Agent {
        id: "pi",
        name: "Pi",
        maker: "Earendil",
        about: "A minimal agent for the terminal to build your own on, with any model.",
        bins: &["pi"],
        install: &[
            Way { os: UNIX, by: "Script", command: "curl -fsSL https://pi.dev/install.sh | sh" },
            Way { os: WINDOWS, by: "PowerShell", command: "powershell -c \"irm https://pi.dev/install.ps1 | iex\"" },
            Way { os: ANY, by: "npm (needs Node.js 22.19 or later)", command: "npm install -g --ignore-scripts @earendil-works/pi-coding-agent" },
        ],
        sign_in: "pi",
        sign_in_how: "Type /login and choose a subscription or an API key, then /model to choose a model.",
        plans: "Works with a ChatGPT plan, an API key from most providers, or a model on this computer.",
        key_env: &["ANTHROPIC_API_KEY", "OPENAI_API_KEY", "GEMINI_API_KEY"],
        home: "~/.pi/agent",
        signed: &["~/.pi/agent/auth.json"],
        keychain: "",
        version_arg: "--version",
        site: "https://pi.dev",
        docs: "https://pi.dev/docs/latest",
        reads: Some(AgentId::Pi(crate::harness::Harness::PI)),
        apps: &[],
        download: "",
        with_emaki: "",
        accent: "",
    },
];

/// What is worth having with the agents and is not one: git, optional
/// for Emaki, with GitHub's tool for a repository online. It stands as
/// an `Agent` for its card and page; installed on its page means git
/// (`git_here`), and what `bins` finds is GitHub's `gh`.
const TOOLS: &[Agent] = &[Agent {
    id: "github",
    name: "GitHub",
    maker: "Recommended",
    about: "Git and GitHub let Emaki show changes and branches, commit, fetch and publish.",
    bins: &["gh"],
    install: &[Way { os: MAC, by: "Homebrew", command: "brew install gh" }, Way { os: WINDOWS, by: "winget", command: "winget install --id GitHub.cli" }],
    sign_in: "gh auth login",
    sign_in_how: "Choose GitHub.com and HTTPS, and say yes to signing git in.",
    plans: "",
    key_env: &[],
    home: "",
    signed: &["~/.config/gh/hosts.yml"],
    keychain: "gh:github.com",
    version_arg: "--version",
    site: "https://github.com",
    docs: "https://cli.github.com/manual/",
    reads: None,
    apps: &[],
    download: "",
    with_emaki: "Lets Emaki show changes and branches, and commit.",
    // Orchid, near the violet GitHub Desktop wore.
    accent: "orchid",
}];

/// Where GitHub Desktop is downloaded: an app for the same repositories,
/// offered on Git's page and needed by nothing here.
pub const GITHUB_DESKTOP: &str = "https://desktop.github.com/download/";
/// GitHub's tool for a system with no command of ours for it.
pub const GH_INSTALL: &str = "https://github.com/cli/cli#installation";

/// What gets git on a Mac: Apple's command line tools, which git
/// comes with. Without them `/usr/bin/git` only asks for them.
pub const GIT_MAC: &str = "xcode-select --install";
/// Git on Ubuntu and Debian, the example the page gives for Linux.
pub const GIT_LINUX: &str = "sudo apt install git";
/// Where Git for Windows is downloaded.
pub const GIT_WINDOWS: &str = "https://git-scm.com/downloads/win";
/// The program a way of installing needs on the machine, for a way that
/// needs one the machine may lack: Homebrew, npm, winget. A script or
/// PowerShell needs none.
pub fn way_program(by: &str) -> Option<&'static str> {
    match by.split_whitespace().next().unwrap_or("") {
        "Homebrew" => Some("brew"),
        "npm" => Some("npm"),
        "winget" => Some("winget"),
        _ => None,
    }
}

/// Which of the programs ways need (`way_program`) are here, found in
/// `dirs` as an agent's program is.
pub fn way_programs_in(dirs: &[PathBuf]) -> Vec<&'static str> {
    let suffixes: &[&str] = if cfg!(windows) { &[".exe", ".cmd", ""] } else { &[""] };
    ["brew", "npm", "winget"].into_iter().filter(|p| dirs.iter().any(|d| suffixes.iter().any(|s| d.join(format!("{p}{s}")).is_file()))).collect()
}

/// What starts a shell afresh, so it reads its profile again and finds
/// a program an installer has just put on its `PATH`.
pub const SHELL_AGAIN: &str = "exec $SHELL -l";

/// What Claude Code's documentation has a person run on Windows when its
/// installer says its folder is not on the PATH, which that installer
/// leaves as it is (Troubleshoot installation, Verify your PATH): the
/// documentation's two lines, on one. Codex's installer adds its own.
pub const CLAUDE_WINDOWS_PATH: &str = "$currentPath = [Environment]::GetEnvironmentVariable('PATH', 'User'); [Environment]::SetEnvironmentVariable('PATH', \"$currentPath;$env:USERPROFILE\\.local\\bin\", 'User')";

/// The line to run after a way's install, where its maker gives one:
/// Claude Code's PATH on Windows, by its own installer.
pub fn after_install(agent: &Agent, way: &Way) -> Option<&'static str> {
    (agent.id == "claude-code" && way.os == WINDOWS && way.by == "PowerShell").then_some(CLAUDE_WINDOWS_PATH)
}

/// Git on this machine: whether it is there to use, and the name and
/// address commits are signed with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Git {
    pub ready: bool,
    pub name: String,
    pub email: String,
}

/// Look at git here. On a Mac, whether Apple's command line tools are
/// set up, asked of `xcode-select` and not of git: the git a Mac comes
/// with opens a window offering to install them when it is run without
/// them. Its name and address only once it is there.
pub fn git_here() -> Git {
    let quiet = |cmd: &mut Command| cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).output().ok();
    let ready = if cfg!(target_os = "macos") {
        quiet(crate::process::command("xcode-select").arg("-p")).is_some_and(|o| o.status.success())
    } else {
        let suffix = if cfg!(windows) { ".exe" } else { "" };
        search_dirs().iter().any(|d| d.join(format!("git{suffix}")).is_file())
    };
    if !ready {
        return Git::default();
    }
    let get = |key: &str| quiet(crate::process::command("git").args(["config", "--global", key])).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    Git { ready, name: get("user.name"), email: get("user.email") }
}

/// The line that tells git who commits are by, for the shell of `os`:
/// each value in single quotes, which neither a shell nor PowerShell
/// reads anything inside, and `;` between the two, which both take.
pub fn git_identity_command(name: &str, email: &str, os: Os) -> String {
    let quote = |v: &str| if os == Os::Windows { format!("'{}'", v.replace('\'', "''")) } else { format!("'{}'", v.replace('\'', "'\\''")) };
    format!("git config --global user.name {}; git config --global user.email {}", quote(name), quote(email))
}

/// What looking for one agent found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// The program, when it is installed.
    pub path: Option<PathBuf>,
    /// What its `--version` says, as a dotted number; empty when it did
    /// not answer.
    pub version: String,
    /// Whether its settings folder is there. An editor's extension can
    /// leave one, so it does not say the program is installed.
    pub home: bool,
    /// Whether a sign-in was seen: one of the files it leaves, its item
    /// in the keychain, or a key in the environment. Not seen is not
    /// "signed out".
    pub signed: bool,
}

impl Found {
    pub fn installed(&self) -> bool {
        self.path.is_some()
    }
}

/// The folders a program is looked for in: `PATH`, then where installers
/// put things when `PATH` does not say. An app started from the Dock has
/// the system's `PATH` until the login shell's is asked for.
pub fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    // What an installer added since the app started (winget's links among them).
    dirs.extend(crate::driver::windows_path_now().map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default());
    let home = paths::home();
    for d in [".local/bin", ".claude/local", ".npm-global/bin", ".npm/bin", ".bun/bin", ".volta/bin", ".asdf/shims", ".local/share/mise/shims", ".cargo/bin", ".deno/bin", "Library/pnpm", ".opencode/bin", ".amp/bin"] {
        dirs.push(home.join(d));
    }
    if cfg!(windows) {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(appdata).join("npm"));
        }
        // The Antigravity CLI's installer.
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local).join("agy").join("bin"));
        }
    } else {
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
    }
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| seen.insert(d.clone()));
    dirs
}

/// A path of the catalog's with what stands for a folder filled in:
/// "~", and on Windows a variable between percent signs. None when the
/// variable is not set, as on a system the path is not for.
fn app_path(path: &str) -> Option<PathBuf> {
    match path.strip_prefix('%').and_then(|rest| rest.split_once('%')) {
        Some((var, rest)) => std::env::var_os(var).map(|v| PathBuf::from(v).join(rest.trim_start_matches('/'))),
        None => Some(paths::expand_tilde(path)),
    }
}

/// The agent's program in `dirs`, the first there is; for an app, where
/// it is installed.
pub fn find_in(agent: &Agent, dirs: &[PathBuf]) -> Option<PathBuf> {
    find_any(agent.bins, dirs).or_else(|| agent.apps.iter().filter_map(|a| app_path(a)).find(|p| p.exists()))
}

/// The program of that name in `dirs`, the first there is.
pub fn find_named(bin: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    find_any(&[bin], dirs)
}

fn find_any(bins: &[&str], dirs: &[PathBuf]) -> Option<PathBuf> {
    let suffixes: &[&str] = if cfg!(windows) { &[".exe", ".cmd", ""] } else { &[""] };
    dirs.iter().flat_map(|dir| bins.iter().flat_map(move |bin| suffixes.iter().map(move |suffix| dir.join(format!("{bin}{suffix}"))))).find(|p| p.is_file())
}

/// The dotted number in what a `--version` printed: "2.1.3 (Claude
/// Code)", "codex-cli 0.50.0", "v1.4" all hold one.
pub fn version_from(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || matches!(c, '/' | ',' | '(' | ')' | '@'))
        .map(|t| t.trim_start_matches('v'))
        .find(|t| t.starts_with(|c: char| c.is_ascii_digit()) && t.contains('.'))
        .map(|t| t.trim_end_matches(|c: char| !c.is_ascii_alphanumeric()).to_string())
        .unwrap_or_default()
}

/// How long a program has to say its version. One written for Node
/// takes a second on a cold start.
const VERSION_WAIT: Duration = Duration::from_secs(6);

/// What `program` says when asked its version with `arg`, with `dirs` as its `PATH` (a script
/// with a `node` first line needs to find one). Empty when it does not
/// answer in time.
pub fn version_of(program: &Path, arg: &str, dirs: &[PathBuf]) -> String {
    let mut cmd = crate::process::command(program);
    cmd.arg(arg).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    // An agent asked from inside a session of another must not take
    // itself for that session's child.
    cmd.env_clear().envs(crate::driver::child_env());
    if let Ok(path) = std::env::join_paths(dirs) {
        cmd.env("PATH", path);
    }
    let Ok(mut child) = cmd.spawn() else { return String::new() };
    let Some(mut out) = child.stdout.take() else { return String::new() };
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut out, &mut text);
        text
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() < VERSION_WAIT => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return String::new();
            }
        }
    }
    version_from(&reader.join().unwrap_or_default())
}

/// Whether a Mac's keychain holds an item of that name. Its attributes
/// are asked for and never its secret, so the system asks the person
/// nothing.
fn in_keychain(item: &str) -> bool {
    if !cfg!(target_os = "macos") || item.is_empty() {
        return false;
    }
    let mut args = vec!["find-generic-password", "-s"];
    match item.split_once('/') {
        Some((service, account)) => args.extend([service, "-a", account]),
        None => args.push(item),
    }
    crate::process::command("/usr/bin/security")
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Whether a sign-in to an agent can be seen from outside.
pub fn signed_in(agent: &Agent) -> bool {
    agent.key_env.iter().any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty())) || agent.signed.iter().any(|f| paths::expand_tilde(f).is_file()) || in_keychain(agent.keychain)
}

/// One agent looked for in `dirs`.
pub fn detect_in(agent: &Agent, dirs: &[PathBuf]) -> Found {
    let path = find_in(agent, dirs);
    let home = !agent.home.is_empty() && paths::expand_tilde(agent.home).is_dir();
    let (version, signed) = match &path {
        // An app is not asked its version: run, it would open its window.
        Some(p) => (if agent.version_arg.is_empty() { String::new() } else { version_of(p, agent.version_arg, dirs) }, signed_in(agent)),
        None => (String::new(), false),
    };
    Found { path, version, home, signed }
}

/// Every agent in the catalog looked for, each on a thread of its own
/// since each waits on a program: in the catalog's order. Blocking for
/// as long as the slowest takes to say its version.
pub fn detect_all() -> Vec<(&'static str, Found)> {
    let dirs = search_dirs();
    std::thread::scope(|s| {
        let jobs: Vec<_> = ALL.iter().chain(TOOLS).map(|a| (a.id, s.spawn(|| detect_in(a, &dirs)))).collect();
        jobs.into_iter().map(|(id, j)| (id, j.join().unwrap_or_default())).collect()
    })
}

/// Where the thing a way's command installs is published, when that is
/// an address that can be asked whether it is still there: the script a
/// command downloads, Homebrew's page for a formula or a cask, npm's or
/// PyPI's for a package. None for a way with no such address (winget,
/// Scoop, a tap of somebody's own).
pub fn source_of(way: &Way) -> Option<String> {
    let words: Vec<&str> = way.command.split_whitespace().map(|w| w.trim_matches(|c| c == '"' || c == '\'' || c == ';')).collect();
    if let Some(url) = words.iter().find(|w| w.starts_with("https://")) {
        return Some(url.to_string());
    }
    let last = words.last().copied()?;
    match words.as_slice() {
        ["brew", "install", "--cask", _] => Some(format!("https://formulae.brew.sh/api/cask/{last}.json")),
        ["brew", "install", name] if !name.contains('/') => Some(format!("https://formulae.brew.sh/api/formula/{last}.json")),
        ["npm", "install", "-g", pkg] => Some(format!("https://registry.npmjs.org/{}", pkg.rsplit_once('@').filter(|(name, _)| !name.is_empty()).map_or(*pkg, |(name, _)| name))),
        ["pipx", "install", pkg] => Some(format!("https://pypi.org/pypi/{pkg}/json")),
        _ => None,
    }
}

/// Whether a way's source is still published: asked of the network,
/// with no body read. `Some(false)` only when the host says for certain
/// that it is gone; an address that could not be asked, or a host that
/// will not say, is `None`, since no network is not a stale command.
fn published(url: &str) -> Option<bool> {
    let agent = ureq::AgentBuilder::new().redirects(8).timeout(Duration::from_secs(12)).user_agent(&format!("emaki/{}", crate::version())).build();
    match agent.head(url).call() {
        Ok(_) => Some(true),
        Err(ureq::Error::Status(404 | 410, _)) => Some(false),
        Err(_) => None,
    }
}

/// The commands of the catalog whose source is gone: the ones a maker
/// has since renamed or withdrawn. Blocking on the network, each
/// address on a thread of its own. This says a command no longer works;
/// it cannot say a maker now recommends another, which only a new
/// release of the catalog does.
pub fn stale_commands() -> Vec<&'static str> {
    let asked: Vec<(&'static str, String)> = ALL.iter().chain(TOOLS).flat_map(|a| a.install.iter()).filter_map(|w| source_of(w).map(|u| (w.command, u))).collect();
    std::thread::scope(|s| {
        let jobs: Vec<_> = asked.iter().map(|(command, url)| (*command, s.spawn(|| published(url)))).collect();
        jobs.into_iter().filter_map(|(command, j)| (j.join().ok().flatten() == Some(false)).then_some(command)).collect()
    })
}

/// What put an agent's program where it is, and so what updates it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstalledBy {
    /// Codex's own installer or Pi's, which keeps each release in a folder
    /// of its own and a link to the one in use.
    Script,
    Homebrew,
    Npm,
    Other,
}

/// What installed the agent found at `path`, told by where the program
/// really is: the command on the `PATH` is a link for every one of these,
/// and npm's under nvm says nothing of npm by itself.
pub fn installed_by(path: &Path) -> InstalledBy {
    let p = real_path(path);
    if p.contains("/packages/standalone/") || p.ends_with("/agent/bin/pi") {
        InstalledBy::Script
    } else if p.contains("/node_modules/") || p.contains("/npm/") {
        InstalledBy::Npm
    } else if p.contains("/Caskroom/") || p.contains("/Cellar/") {
        InstalledBy::Homebrew
    } else {
        InstalledBy::Other
    }
}

/// `path` with its links followed, its separators `/` on every system.
fn real_path(path: &Path) -> String {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()).to_string_lossy().replace('\\', "/")
}

/// The newest release of an agent that does not update itself, as a
/// dotted number, asked of what installed the one at `path`: Homebrew's
/// cask follows a release by hours, and its upgrade to a version it does
/// not have yet would read as failed. Claude Code and the Antigravity CLI
/// update themselves as they run; Codex asks in its terminal and Pi says
/// so there, which the window does not show unless the CLI layout is open. None for an agent
/// that updates itself, and when the network does not say. Blocking.
pub fn latest_version(agent: &Agent, path: &Path) -> Option<String> {
    let (url, key) = match installed_by(path) {
        InstalledBy::Npm if agent.id == "pi" => ("https://registry.npmjs.org/@earendil-works/pi-coding-agent/latest", "version"),
        _ if agent.id == "pi" => ("https://pi.dev/api/installer/releases/latest", "version"),
        _ if agent.id != "codex" => return None,
        InstalledBy::Homebrew => ("https://formulae.brew.sh/api/cask/codex.json", "version"),
        InstalledBy::Npm => ("https://registry.npmjs.org/@openai/codex/latest", "version"),
        InstalledBy::Script | InstalledBy::Other => ("https://api.github.com/repos/openai/codex/releases/latest", "tag_name"),
    };
    let http = ureq::AgentBuilder::new().redirects(4).timeout(Duration::from_secs(12)).user_agent(&format!("emaki/{}", crate::version())).build();
    let text = http.get(url).set("Accept", "application/json").call().ok()?.into_string().ok()?;
    let body: serde_json::Value = serde_json::from_str(&text).ok()?;
    // `rust-v0.175.0`: the number after the tag's words.
    let v = version_from(body.get(key)?.as_str()?.trim_start_matches(|c: char| !c.is_ascii_digit()));
    (!v.is_empty()).then_some(v)
}

/// Whether the agent at `path` may be updated with nobody asking: only
/// where that takes nothing from under an agent at work and moves nothing
/// the person set. Everything else keeps its button.
///
/// Codex's own installer puts a release beside the others and removes none
/// that is open, so a Codex running goes on as it was; one the person
/// pinned to a release stays there (`follows_latest`). Homebrew and npm
/// put the new files where the old ones were, so they wait until no Codex
/// runs, and on Windows, where that is not asked, for the person.
pub fn updates_unasked(agent: &Agent, path: &Path) -> bool {
    match installed_by(path) {
        // Pi's installer keeps no word of what it does with a release
        // that is open, so it waits until no Pi runs.
        InstalledBy::Script if agent.id == "pi" => !is_running(agent),
        InstalledBy::Script => follows_latest(path),
        InstalledBy::Npm if ["/.bun/", "/pnpm/"].iter().any(|other| real_path(path).contains(other)) => false,
        InstalledBy::Homebrew | InstalledBy::Npm => !is_running(agent),
        InstalledBy::Other => false,
    }
}

/// Whether the release of Codex's own installer at `path` is the one it
/// chose as the newest: it writes that release's name in
/// `auto-update-version`, and takes the file away when told a release.
fn follows_latest(path: &Path) -> bool {
    let real = real_path(path);
    let Some((root, rest)) = real.split_once("/packages/standalone/releases/") else { return false };
    let release = rest.split('/').next().unwrap_or("");
    std::fs::read_to_string(format!("{root}/packages/standalone/auto-update-version")).is_ok_and(|v| !release.is_empty() && v.trim() == release)
}

/// Whether the agent's program runs anywhere on this computer, in a
/// terminal of the person's too. Said to when it cannot be asked.
fn is_running(agent: &Agent) -> bool {
    if !cfg!(unix) {
        return true;
    }
    match crate::process::command("ps").args(["-axo", "args="]).output() {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).lines().any(|l| runs(l, agent.bins)),
        _ => true,
    }
}

/// Whether a process's command line is one of `bins`: by itself, or as
/// the script its interpreter was given (`node …/bin/codex`).
pub fn runs(line: &str, bins: &[&str]) -> bool {
    line.split_whitespace().take(2).any(|w| bins.contains(&w.rsplit('/').next().unwrap_or(w)))
}

/// Run an agent's update command (`update_command`) for the agent at
/// `path`, through the system's shell with no input: the last lines it printed when it fails. Blocking, for as
/// long as the installer takes.
pub fn run_update(agent: &Agent, path: &Path) -> Result<(), String> {
    let line = update_command(agent, path).ok_or_else(String::new)?;
    let mut cmd = if cfg!(windows) {
        let mut c = crate::process::command("cmd");
        c.args(["/C", line]);
        c
    } else {
        let mut c = crate::process::command("/bin/sh");
        c.args(["-c", line]);
        c
    };
    let out = cmd.stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let said = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let lines: Vec<&str> = said.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect();
    Err(lines[lines.len().saturating_sub(6)..].join("\n"))
}

/// Whether dotted number `a` is newer than `b`.
pub fn newer(a: &str, b: &str) -> bool {
    crate::update::is_newer(a, b)
}

/// The command that updates an agent installed at `path`, by how it was
/// installed: the maker's own words where the agent gives them (Codex's
/// terminal offers its installer, unattended), else the package manager's
/// upgrade of what its install command put there.
pub fn update_command(agent: &Agent, path: &Path) -> Option<&'static str> {
    Some(match installed_by(path) {
        InstalledBy::Npm if agent.id == "pi" => "npm install -g --ignore-scripts @earendil-works/pi-coding-agent@latest",
        InstalledBy::Script if agent.id == "pi" => "pi update",
        _ if agent.id != "codex" => return None,
        InstalledBy::Homebrew => "brew upgrade --cask codex",
        InstalledBy::Npm => "npm install -g @openai/codex@latest",
        InstalledBy::Script | InstalledBy::Other if cfg!(windows) => "powershell -ExecutionPolicy ByPass -c \"irm https://chatgpt.com/codex/install.ps1 | iex\"",
        InstalledBy::Script | InstalledBy::Other => "curl -fsSL https://chatgpt.com/codex/install.sh | CODEX_NON_INTERACTIVE=1 sh",
    })
}
