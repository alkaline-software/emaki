//! Commands the person ran in an agent's shell (`!cmd`) that the agent's
//! transcript does not have. The Antigravity CLI shows one on its screen
//! and writes it nowhere, and Pi writes nothing until a session has a
//! message. The window reads such a command off the screen, keeps it here
//! and sets it among the rounds at its time (`weave`). Nothing of it
//! goes to a transcript or to the agent.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::{CallStatus, Item, Round, Session, Source, ToolCall, ToolKind};
use crate::paths;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Said {
    /// When it was sent, in Unix seconds.
    pub at: f64,
    pub command: String,
    pub output: String,
    /// It ended, or was stopped.
    pub done: bool,
}

/// What the id of a round made from one begins with.
const ID: &str = "shell-said-";

fn file(session_id: &str) -> PathBuf {
    let name: String = session_id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    paths::state_dir().join("shell").join(format!("{name}.json"))
}

pub fn load(session_id: &str) -> Vec<Said> {
    std::fs::read(file(session_id)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save(session_id: &str, said: &[Said]) {
    if let Ok(v) = serde_json::to_vec(said) {
        let _ = paths::write_atomic(&file(session_id), &v);
    }
}

/// The session is gone for good, or has another id.
pub fn remove(session_id: &str) {
    let _ = std::fs::remove_file(file(session_id));
}

/// The commands among the session's rounds, each at its time, in place of
/// any set there before. One the transcript has by now is its own.
/// `runs` is whether the agent's CLI is there to still be running one.
pub fn weave(session: &mut Session, said: &[Said], runs: bool) {
    session.rounds.retain(|r| !r.uuid.starts_with(ID));
    let time = |r: &Round| chrono::DateTime::parse_from_rfc3339(&r.ts).ok().map(|t| t.timestamp_millis() as f64 / 1000.);
    for s in said {
        if session.rounds.iter().any(|r| r.source == Source::Shell && !r.uuid.starts_with(ID) && r.prompt.trim() == s.command.trim() && time(r).is_some_and(|t| t >= s.at - 1.)) {
            continue;
        }
        let ts = chrono::DateTime::from_timestamp_millis((s.at * 1000.) as i64).map(|t| t.to_rfc3339()).unwrap_or_default();
        let id = format!("{ID}{}", (s.at * 1000.) as i64);
        let mut input = serde_json::Map::new();
        input.insert("command".into(), s.command.clone().into());
        let failed = s.output.lines().last().is_some_and(|l| l.trim().strip_prefix("exit status ").is_some_and(|n| n.parse::<i32>().is_ok()));
        let status = match (s.done, runs) {
            (false, true) => CallStatus::Pending,
            (false, false) => CallStatus::Interrupted,
            _ if failed => CallStatus::Error,
            _ => CallStatus::Ok,
        };
        let call = ToolCall { uuid: id.clone(), ts: ts.clone(), id: id.clone(), name: "Bash".into(), tool_kind: ToolKind::Bash, subject: crate::build::one_line(&s.command, 110), input, status, stdout: s.output.clone(), result_text: s.output.clone(), ..Default::default() };
        let at = session.rounds.iter().position(|r| time(r).is_some_and(|t| t > s.at)).unwrap_or(session.rounds.len());
        session.rounds.insert(at, Round { index: at + 1, uuid: id, ts: ts.clone(), end_ts: ts, prompt: s.command.clone(), source: Source::Shell, items: vec![Item::Tool(call)], ..Default::default() }.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_stands_at_its_time_until_the_transcript_has_it() {
        let round = |at: i64, prompt: &str, source: Source| Round { uuid: format!("r{at}"), ts: chrono::DateTime::from_timestamp(at, 0).unwrap().to_rfc3339(), prompt: prompt.into(), source, ..Default::default() };
        let mut s = Session { rounds: vec![round(100, "hi", Source::User).into(), round(200, "bye", Source::User).into()], ..Default::default() };
        let said = [Said { at: 150., command: "ls".into(), output: "a\nexit status 2".into(), done: true }, Said { at: 250., command: "sleep 9".into(), ..Default::default() }];
        let prompts = |s: &Session| s.rounds.iter().map(|r| r.prompt.clone()).collect::<Vec<_>>();
        let status = |s: &Session, i: usize| s.rounds[i].tool_calls().next().unwrap().status;
        weave(&mut s, &said, true);
        weave(&mut s, &said, true);
        assert_eq!(prompts(&s), ["hi", "ls", "bye", "sleep 9"], "each once, at its time");
        assert_eq!((status(&s, 1), status(&s, 3)), (CallStatus::Error, CallStatus::Pending));
        weave(&mut s, &said, false);
        assert_eq!(status(&s, 3), CallStatus::Interrupted);
        s.rounds.push(round(251, "sleep 9", Source::Shell).into());
        weave(&mut s, &said, true);
        assert_eq!(prompts(&s), ["hi", "ls", "bye", "sleep 9"]);
        assert_eq!(s.rounds[3].uuid, "r251");
    }
}
