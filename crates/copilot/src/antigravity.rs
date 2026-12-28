//! The home Antigravity is given: a folder of the product's, with none of the person's settings, rules, skills or MCP servers in it, where the program finds what it is told to be and no place to keep a question.
//!
//! Antigravity has no word for a session that is not kept: it writes every conversation, its transcript, its title and a log with both in the folders of its home, and lists it. Here each of those folders is an empty file, so nothing can be made in it, and the program goes on with the conversation in memory alone. The person's own home (`~/.gemini`) is never the one: a suggestion would stand in their list. The sign-in is the system's keychain's, where the program finds it by itself whatever its home is; no copy of it is here.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Result;
use std::path::Path;

/// The folders it would keep a conversation in, under the home's `antigravity-cli`.
const KEEPS: [&str; 5] = ["conversations", "brain", "annotations", "implicit", "log"];

/// The home beside the empty folder its sessions are in, made ready, and the name there of an agent that is that system prompt and has none of Antigravity's tools.
pub(crate) fn home(folder: &Path, system: &str) -> Result<(String, String)> {
    let mut name = folder.file_name().unwrap_or_default().to_os_string();
    name.push("-antigravity");
    let home = folder.with_file_name(name);
    let (own, agents) = (home.join("antigravity-cli"), home.join("config").join("agents"));
    std::fs::create_dir_all(&own)?;
    std::fs::create_dir_all(&agents)?;
    for name in KEEPS {
        let place = own.join(name);
        if place.is_dir() {
            std::fs::remove_dir_all(&place)?;
        }
        if !place.exists() {
            std::fs::write(&place, "")?;
        }
    }
    let mut hash = DefaultHasher::new();
    system.hash(&mut hash);
    let agent = format!("says-{:016x}", hash.finish());
    // Without `excludeDefaultComponents` it has Antigravity's own instructions and every tool. With it one is left, `manage_task`, which lists and stops the shell commands the session has started, and it can start none.
    let words = format!("---\nname: {agent}\ndescription: Answers from the words given alone.\nexcludeDefaultComponents: true\ntools: []\nsubagent: false\n---\n{system}\n");
    let file = agents.join(format!("{agent}.md"));
    if std::fs::read_to_string(&file).ok().as_deref() != Some(words.as_str()) {
        std::fs::write(&file, words)?;
    }
    Ok((home.to_string_lossy().into(), agent))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_home_has_no_place_for_a_conversation_and_an_agent_with_no_tool() {
        let base = std::env::temp_dir().join(format!("copilot-home-{}", std::process::id()));
        let folder = base.join("copilot");
        std::fs::create_dir_all(base.join("copilot-antigravity/antigravity-cli/brain/old")).unwrap();
        let (at, name) = home(&folder, "Say what it does.").unwrap();
        for place in KEEPS {
            assert!(std::fs::create_dir_all(Path::new(&at).join("antigravity-cli").join(place).join("one")).is_err(), "{place}");
        }
        let words = std::fs::read_to_string(Path::new(&at).join(format!("config/agents/{name}.md"))).unwrap();
        assert!(words.contains("\nexcludeDefaultComponents: true\ntools: []\n") && words.ends_with("---\nSay what it does.\n"));
        assert_ne!(home(&folder, "Say it shorter.").unwrap().1, name);
        assert_eq!(home(&folder, "Say what it does.").unwrap(), (at, name));
        let _ = std::fs::remove_dir_all(base);
    }
}
