//! The agents there are, what each offers, and what a product gives them.

use std::path::PathBuf;

/// An agent whose own program answers a small question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Agent {
    Claude,
    Codex,
    /// Google's, whose program is `agy`.
    Antigravity,
}

impl Agent {
    pub const ALL: [Agent; 3] = [Agent::Claude, Agent::Codex, Agent::Antigravity];

    /// The name it is kept under in a product's settings.
    pub fn key(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::Antigravity => "antigravity",
        }
    }

    /// The program it is run by.
    pub fn program(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::Antigravity => "agy",
        }
    }

    pub fn of(key: &str) -> Option<Agent> {
        Agent::ALL.into_iter().find(|a| a.key() == key)
    }

    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude Code",
            Agent::Codex => "Codex",
            Agent::Antigravity => "Antigravity",
        }
    }

    /// Who makes it, to whom what is asked goes.
    pub fn maker(self) -> &'static str {
        match self {
            Agent::Claude => "Anthropic",
            Agent::Codex => "OpenAI",
            Agent::Antigravity => "Google",
        }
    }

    /// The color its mark is known by, `0xrrggbb`, on a light page or a dark one.
    pub fn color(self, dark: bool) -> u32 {
        match (self, dark) {
            (Agent::Claude, _) => 0xD97757,
            (Agent::Codex, false) => 0x5F9E6E,
            (Agent::Codex, true) => 0x79B487,
            (Agent::Antigravity, false) => 0x1A73E8,
            (Agent::Antigravity, true) => 0x8AB4F8,
        }
    }

    /// The command that signs a person in, in a terminal.
    pub fn sign_in(self) -> &'static str {
        match self {
            Agent::Claude => "claude auth login",
            Agent::Codex => "codex login",
            Agent::Antigravity => "agy login",
        }
    }

    /// Its maker's page on how to install it.
    pub fn install_page(self) -> &'static str {
        match self {
            Agent::Claude => "https://code.claude.com/docs/en/setup",
            Agent::Codex => "https://developers.openai.com/codex/cli",
            Agent::Antigravity => "https://antigravity.google/docs/install/",
        }
    }

    /// The variable that names another program in its place, for a test and a probe.
    fn stand_in(self) -> &'static str {
        match self {
            Agent::Claude => "STUDIO_CLAUDE",
            Agent::Codex => "STUDIO_CODEX",
            Agent::Antigravity => "STUDIO_ANTIGRAVITY",
        }
    }
}

/// A model an agent offers: the name it takes on the wire, what to call it, and the agent's line on it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Model {
    pub key: String,
    pub label: String,
    pub detail: String,
    /// The id the key runs as, where the agent says.
    pub resolved: String,
}

/// What an agent said of itself, with no model called.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offer {
    pub signed_in: bool,
    pub models: Vec<Model>,
}

/// Claude Code's fast model, by the name that is always its newest one.
pub const FAST_CLAUDE: &str = "haiku";

/// What Google calls its fast models by, the fastest first: Antigravity's list has names alone.
const FAST_GEMINI: [&str; 3] = ["lite", "flash", "helium"];

/// The first of those models whose own description says it is fast.
pub fn light_of<'a>(models: impl Iterator<Item = (&'a str, &'a str)>) -> Option<String> {
    let models: Vec<(&str, &str)> = models.collect();
    let says = |word: &str| models.iter().find(|(_, detail)| detail.to_lowercase().contains(word)).map(|(key, _)| key.to_string());
    says("fast").or_else(|| says("affordable")).or_else(|| says("efficient"))
}

/// An agent's fast model by its own list. Claude Code's is `FAST_CLAUDE` while the list has it, else the first the list calls fast. Codex's is the first its list calls fast, since its names change with every release; with no list, none. Antigravity's is the first of a fast family's name, else the first there is.
pub fn fast_model<'a>(agent: Agent, models: impl Iterator<Item = (&'a str, &'a str, &'a str)> + Clone) -> Option<String> {
    let fast = light_of(models.clone().map(|(key, _, detail)| (key, detail)));
    match agent {
        Agent::Codex => fast,
        Agent::Antigravity => fast.or_else(|| FAST_GEMINI.iter().find_map(|name| models.clone().find(|(key, ..)| key.contains(name))).map(|(key, ..)| key.to_string())).or_else(|| models.clone().next().map(|(key, ..)| key.to_string())),
        Agent::Claude => {
            let mut all = models.clone().peekable();
            let listed = all.peek().is_none() || all.any(|(key, ..)| key == FAST_CLAUDE);
            Some(if listed { FAST_CLAUDE.to_string() } else { fast.unwrap_or_else(|| FAST_CLAUDE.into()) })
        }
    }
}

type Finds = Box<dyn Fn(Agent) -> Option<PathBuf> + Send + Sync>;
type Gives = Box<dyn Fn() -> Vec<(String, String)> + Send + Sync>;

/// What a product gives the agents' programs: where they are, their environment, and the empty folder they run in.
pub struct House {
    /// Who asks, said to an agent whose wire wants a name.
    pub name: &'static str,
    pub version: &'static str,
    pub program: Finds,
    pub env: Gives,
    pub folder: PathBuf,
}

impl House {
    /// The programs a person has, found where their tools are, with the environment the product was started with. `folder` is one of the product's own that holds nothing.
    pub fn usual(name: &'static str, version: &'static str, folder: PathBuf) -> House {
        House {
            name,
            version,
            program: Box::new(|agent| match std::env::var_os(agent.stand_in()).filter(|p| !p.is_empty()) {
                Some(p) => Some(PathBuf::from(p)).filter(|p| p.is_file()),
                None => file_core::editing::find_program(agent.program()),
            }),
            // A product started from inside a session of Claude Code's or Antigravity's would hand its child that session's id and token. Where its data is kept stays the person's word.
            env: Box::new(|| std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?))).filter(|(k, _)| !k.starts_with("CLAUDE") && !k.starts_with("ANTIGRAVITY_") || k == "CLAUDE_CONFIG_DIR").collect()),
            folder,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antigravitys_fast_model_is_known_by_its_name() {
        let fast = |keys: &[&str]| fast_model(Agent::Antigravity, keys.iter().map(|k| (*k, "", "")));
        assert_eq!(fast(&["gemini-4-neon", "gemini-4-hydrogen", "gemini-helium"]).as_deref(), Some("gemini-helium"));
        assert_eq!(fast(&["gemini-helium", "gemini-3.8-flash"]).as_deref(), Some("gemini-3.8-flash"));
        assert_eq!(fast(&["gemini-9-new", "gemini-9-other"]).as_deref(), Some("gemini-9-new"));
        assert_eq!(fast(&[]), None);
        // Said to be fast in its own line, whatever its name.
        assert_eq!(fast_model(Agent::Antigravity, [("a", "", "For hard work"), ("b", "", "Fast and light")].into_iter()).as_deref(), Some("b"));
    }
}
