//! The agents there are, what each offers, and what a product gives them.

use std::path::PathBuf;

/// An agent whose own program answers a small question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Agent {
    Claude,
    Codex,
}

impl Agent {
    pub const ALL: [Agent; 2] = [Agent::Claude, Agent::Codex];

    /// The name it is kept under in a product's settings.
    pub fn key(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
        }
    }

    pub fn of(key: &str) -> Option<Agent> {
        Agent::ALL.into_iter().find(|a| a.key() == key)
    }

    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude Code",
            Agent::Codex => "Codex",
        }
    }

    /// Who makes it, to whom what is asked goes.
    pub fn maker(self) -> &'static str {
        match self {
            Agent::Claude => "Anthropic",
            Agent::Codex => "OpenAI",
        }
    }

    /// The command that signs a person in, in a terminal.
    pub fn sign_in(self) -> &'static str {
        match self {
            Agent::Claude => "claude auth login",
            Agent::Codex => "codex login",
        }
    }

    /// The variable that names another program in its place, for a test and a probe.
    fn stand_in(self) -> &'static str {
        match self {
            Agent::Claude => "STUDIO_CLAUDE",
            Agent::Codex => "STUDIO_CODEX",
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

/// The first of those models whose own description says it is fast.
pub fn light_of<'a>(models: impl Iterator<Item = (&'a str, &'a str)>) -> Option<String> {
    let models: Vec<(&str, &str)> = models.collect();
    let says = |word: &str| models.iter().find(|(_, detail)| detail.to_lowercase().contains(word)).map(|(key, _)| key.to_string());
    says("fast").or_else(|| says("affordable")).or_else(|| says("efficient"))
}

/// An agent's fast model by its own list. Claude Code's is `FAST_CLAUDE` while the list has it, else the first the list calls fast. Codex's is the first its list calls fast, since its names change with every release; with no list, none.
pub fn fast_model<'a>(agent: Agent, models: impl Iterator<Item = (&'a str, &'a str, &'a str)> + Clone) -> Option<String> {
    let fast = light_of(models.clone().map(|(key, _, detail)| (key, detail)));
    match agent {
        Agent::Codex => fast,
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
                None => file_core::editing::find_program(agent.key()),
            }),
            // A product started from inside a session of Claude Code's would hand its child that session's id and token. Where its data is kept stays the person's word.
            env: Box::new(|| std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?))).filter(|(k, _)| !k.starts_with("CLAUDE") || k == "CLAUDE_CONFIG_DIR").collect()),
            folder,
        }
    }
}
