//! One adapter per coding agent. This is the shape borrowed from Wake: each
//! agent knows where its sessions live, how to list them cheaply, and how to
//! parse one into the shared `Session` model. Everything above this layer (the
//! archive, the search index, the app) is agent-agnostic.
//!
//! The archive is the part Wake does not have. `index_all` unions what each
//! agent still has on disk with what emaki archived, so a session the agent
//! deleted stays listed, searchable and readable.

pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod pi;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::archive;
use crate::build::{Phase, TurnState};
use crate::model::{AgentId, CallStatus, Session};
use crate::options::Catalog;
use crate::paths;
use crate::transcript::SessionRef;

pub trait Adapter: Send + Sync {
    fn id(&self) -> AgentId;

    /// Where this agent keeps its sessions, whether or not the paths exist.
    /// The watcher and the archive sweep derive from this.
    fn data_roots(&self) -> Vec<PathBuf>;

    fn detect(&self) -> bool {
        self.data_roots().iter().any(|p| p.exists())
    }

    /// Whether a path (from the watcher or the archive) is one of this agent's
    /// main session files.
    fn owns(&self, path: &Path) -> bool;

    /// Every live session, cheap: a stat and a peek per file.
    fn list(&self, min_size: u64) -> Vec<SessionRef>;

    /// Cheap metadata for one file, live or archived.
    fn peek(&self, path: &Path) -> SessionRef;

    /// The full model for one file.
    fn load_path(&self, path: &Path, cwd_hint: &str) -> Session;

    /// What a session of this agent in `cwd` can be told and set to: its
    /// slash commands, and the modes, models and effort levels it offers,
    /// asked of the agent itself. Blocking, so off the main thread. An
    /// agent the app cannot drive has nothing to offer here.
    fn catalog(&self, _cwd: &str) -> Catalog {
        Catalog::default()
    }

    /// Whether the agent archives sessions itself, into a folder of its
    /// own it can bring them back from, and deletes none by age (Codex).
    /// Emaki's Archive, Unarchive and Delete are then the agent's own, and
    /// Emaki keeps no copy: there is nothing to rescue.
    fn archives_itself(&self) -> bool {
        false
    }

    /// Whether the program is here to be asked (`delete_own`).
    fn present(&self) -> bool {
        true
    }

    /// Archive a session nothing runs in. For an agent that does not
    /// archive itself, Emaki keeps it alone (`archive::release`).
    fn archive(&self, r: &SessionRef) -> Result<(), String> {
        archive::release(r)
    }

    /// Unarchive one, so the agent continues it again: Emaki's copy put
    /// back where the agent keeps it, dated now (`archive::restore`).
    fn unarchive(&self, r: &SessionRef) -> Result<(), String> {
        archive::restore(r).map(|_| ())
    }

    /// Delete the agent's own copy by the agent's own word, where it has
    /// one: true when it did. False leaves its files to go to the trash
    /// with Emaki's.
    fn delete_own(&self, _r: &SessionRef) -> Result<bool, String> {
        Ok(false)
    }

    fn load(&self, r: &SessionRef) -> Session {
        let mut s = self.load_path(&r.path, &r.cwd);
        if s.title.is_empty() {
            s.title = r.title.clone();
        }
        s
    }
}

/// A file's size and modified time, in nanoseconds: what a peek kept by
/// path is checked against.
pub(crate) type Stamp = (u64, u128);

pub(crate) fn stamp(path: &Path) -> Option<Stamp> {
    let st = std::fs::metadata(path).ok()?;
    Some((st.len(), crate::transcript::mtime_ns(&st)))
}

pub fn all() -> Vec<Box<dyn Adapter>> {
    AgentId::all().into_iter().map(for_agent).collect()
}

pub fn for_agent(agent: AgentId) -> Box<dyn Adapter> {
    match agent {
        AgentId::ClaudeCode => Box::new(claude::ClaudeAdapter::new()),
        AgentId::Codex => Box::new(codex::CodexAdapter::new()),
        AgentId::Antigravity => Box::new(antigravity::AntigravityAdapter::new()),
        AgentId::Pi(h) => Box::new(pi::PiAdapter::new(h)),
    }
}

/// The adapter that reads a session where it is: this computer's agents,
/// or their copy from the session's remote (`remote`).
pub fn for_ref(r: &SessionRef) -> Box<dyn Adapter> {
    match (r.remote_id(), r.agent) {
        (Some(d), AgentId::ClaudeCode) => Box::new(claude::ClaudeAdapter::at(crate::remote::claude_projects(d))),
        (Some(d), AgentId::Codex) => Box::new(codex::CodexAdapter::at(crate::remote::codex_home(d))),
        // A remote's Antigravity CLI is not copied here yet: its sessions
        // are none of this computer's.
        (Some(_), AgentId::Antigravity) => Box::new(antigravity::AntigravityAdapter::at(PathBuf::new())),
        // Nor is Pi; what is read of one is the file the ref names.
        (Some(_), agent @ AgentId::Pi(_)) | (None, agent) => for_agent(agent),
    }
}

/// Which agent a file belongs to, by its path shape. Archived copies keep the
/// original layout, so this answers for both.
pub fn agent_for_path(path: &Path) -> AgentId {
    for a in all() {
        if a.owns(path) {
            return a.id();
        }
    }
    AgentId::ClaudeCode
}

pub fn load_path(path: &Path) -> Session {
    for_agent(agent_for_path(path)).load_path(path, "")
}

/// Metadata for every session of every agent, the last active first
/// (`SessionRef::active`): what is still on
/// disk plus what only the archive has. Archived entries are flagged. An
/// agent that archives sessions itself has its own files only: a copy an
/// earlier Emaki kept of one is not read.
pub fn index_all(min_size: u64, enabled: &[String]) -> Vec<SessionRef> {
    // Sessions that ran under our own directory (the explainer's) are not
    // conversations; the directory's old places count too.
    let own = paths::root().to_string_lossy().to_string();
    let legacy: Vec<String> = paths::legacy_roots().iter().map(|old| old.to_string_lossy().to_string()).collect();
    let mut refs: Vec<SessionRef> = Vec::new();
    let mut seen: HashSet<(AgentId, String)> = HashSet::new();
    for adapter in all() {
        if !enabled.is_empty() && !enabled.iter().any(|e| e == adapter.id().as_str()) {
            continue;
        }
        for r in adapter.list(min_size) {
            if seen.insert((r.agent, r.session_id.clone())) {
                refs.push(r);
            }
        }
        if adapter.archives_itself() {
            continue;
        }
        // A session the archive alone has is its fullest copy: a
        // generation set aside, or a copy in another project's folder
        // (`archive::one_copy_each`), is never what stands for it.
        let mut kept: HashMap<(AgentId, String), (bool, u64, SessionRef)> = HashMap::new();
        for (_project, path) in archive::iter_archived(adapter.id()) {
            // Claude Code's session is named by its file: the copy of one it
            // still has is not read to be left out below.
            if adapter.id() == AgentId::ClaudeCode && path.file_stem().is_some_and(|id| seen.contains(&(AgentId::ClaudeCode, id.to_string_lossy().into_owned()))) {
                continue;
            }
            let Ok(st) = std::fs::metadata(&path) else { continue };
            if st.len() < min_size {
                continue;
            }
            let mut r = adapter.peek(&path);
            if !r.cwd.is_empty() && (paths::is_explainer_cwd(&r.cwd, &own) || legacy.iter().any(|old| paths::is_within(&r.cwd, old))) {
                continue;
            }
            if seen.contains(&(r.agent, r.session_id.clone())) {
                continue;
            }
            r.archived = true;
            r.kept = true;
            let main = !path.file_name().is_some_and(|n| n.to_string_lossy().contains(".gen"));
            let rank = (main, st.len());
            match kept.entry((r.agent, r.session_id.clone())) {
                std::collections::hash_map::Entry::Occupied(mut e) if (e.get().0, e.get().1) < rank => {
                    e.insert((main, st.len(), r));
                }
                std::collections::hash_map::Entry::Occupied(_) => {}
                std::collections::hash_map::Entry::Vacant(e) => {
                    e.insert((main, st.len(), r));
                }
            }
        }
        let mut kept: Vec<SessionRef> = kept.into_values().map(|(_, _, r)| r).collect();
        kept.sort_by(|a, b| a.path.cmp(&b.path));
        for r in kept {
            seen.insert((r.agent, r.session_id.clone()));
            refs.push(r);
        }
    }
    // The remotes' sessions, from their copies, each folder written as
    // the remote's (`remote::folder`). Nothing of a remote's is
    // archived here: the copy keeps what its agent deletes.
    // A remote the person disconnected is out of the lists until it is
    // connected again; its copy stays on disk.
    for d in crate::remote::remotes().into_iter().filter(|d| !d.off) {
        let remote_adapters: Vec<Box<dyn Adapter>> = vec![
            Box::new(claude::ClaudeAdapter::at(crate::remote::claude_projects(&d.id))),
            Box::new(codex::CodexAdapter::at(crate::remote::codex_home(&d.id))),
        ];
        for adapter in remote_adapters {
            if !enabled.is_empty() && !enabled.iter().any(|e| e == adapter.id().as_str()) {
                continue;
            }
            for mut r in adapter.list(min_size) {
                // An Emaki there has its explainer's sessions too.
                if r.cwd.is_empty() || paths::is_explainer_cwd(&r.cwd, "") || r.cwd.contains("/.alkaline/emaki/") || r.cwd.contains("/.emaki/") || !seen.insert((r.agent, r.session_id.clone())) {
                    continue;
                }
                r.cwd = crate::remote::folder(&d.id, &r.cwd);
                refs.push(r);
            }
        }
    }
    // A folder the person said moved is read where it went.
    let moves = crate::moves::load();
    if !moves.is_empty() {
        for r in refs.iter_mut().filter(|r| !r.is_remote()) {
            r.moved = moves.now(&r.cwd).unwrap_or_default();
        }
    }
    refs.sort_by(|a, b| b.active.total_cmp(&a.active));
    refs
}

/// Delete a session: the agent's own copy by the agent's word where it
/// has one, then every file left of it handed to `trash`.
pub fn delete_session(r: &SessionRef, trash: impl Fn(&Path) -> Result<(), String>) -> Result<(), String> {
    for_agent(r.agent).delete_own(r)?;
    archive::everything_of(r).iter().try_for_each(|p| trash(p))
}

/// Where a session stands, for agents whose transcripts carry no stop reason:
/// derived from the built model's tail. Where the transcript says when a
/// turn starts and ends (`Session::turn_open`), that decides between
/// working and not: words said in an open turn are commentary on the way,
/// and a call left pending in a turn that is over is not running.
pub fn turn_state_from_session(s: &Session) -> TurnState {
    // What it set running in the background and is still running, which
    // keeps the session at work between turns as Claude Code's does.
    let background = s.shells.iter().filter(|sh| sh.ended.is_empty()).map(|sh| crate::model::Running { started: sh.started.clone(), timeout_ms: sh.timeout_ms }).collect();
    TurnState { background, ..turn_of(s) }
}

fn turn_of(s: &Session) -> TurnState {
    use crate::model::{Item, NoticeVariant, ToolKind};
    let mut st = TurnState::default();
    let Some(last) = s.rounds.last() else { return st };
    st.turn_started = last.ts.clone();
    st.since = if last.end_ts.is_empty() { last.ts.clone() } else { last.end_ts.clone() };
    let pending = last.tool_calls().filter(|c| c.status == CallStatus::Pending).last();
    if let Some(call) = pending.filter(|_| s.turn_open != Some(false)) {
        st.phase = if call.tool_kind == ToolKind::Ask { Phase::NeedsYou } else { Phase::Working };
        st.activity = if call.subject.is_empty() { call.name.clone() } else { call.subject.clone() };
        st.activity_kind = if call.tool_kind == ToolKind::Ask { "ask".into() } else { call.tool_kind.as_str().into() };
        st.tool = call.name.clone();
        return st;
    }
    if s.turn_open == Some(true) {
        st.phase = Phase::Working;
        st.activity = if last.items.is_empty() { "reading the prompt" } else { "thinking" }.into();
        st.activity_kind = "wait".into();
        return st;
    }
    // Stopped by the person, as the transcript says at the round's foot:
    // a prompt with no reply under it would read as working for ever. A
    // setting changed since is said under the stop and is not what the
    // round ended on.
    let foot = last.items.iter().rev().find(|i| !matches!(i, Item::Notice { variant, .. } if variant.setting().is_some()));
    match foot {
        Some(Item::Notice { variant: NoticeVariant::Interrupted, .. }) => {
            st.phase = Phase::YourTurn;
            st.activity = "interrupted".into();
            st.activity_kind = "stop".into();
            return st;
        }
        Some(Item::Notice { variant: NoticeVariant::Error, .. }) if s.turn_open == Some(false) => {
            st.phase = Phase::YourTurn;
            st.activity = "failed".into();
            st.activity_kind = "stop".into();
            return st;
        }
        Some(Item::Tool(call)) if s.turn_open == Some(false) && call.tool_kind == ToolKind::Plan && call.status == CallStatus::Pending => {
            st.phase = Phase::YourTurn;
            st.activity = "plan ready".into();
            st.activity_kind = "plan".into();
            return st;
        }
        _ => {}
    }
    if let Some(text) = last.items.iter().rev().find_map(|i| match i {
        Item::Text { md, .. } => Some(md),
        _ => None,
    }) {
        st.phase = Phase::YourTurn;
        st.activity = "replied".into();
        st.activity_kind = "reply".into();
        let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
        st.reply = crate::build::one_line(&first.replace("**", "").replace('`', ""), 160);
        return st;
    }
    if s.turn_open == Some(false) {
        st.phase = Phase::YourTurn;
        st.activity = "done".into();
        st.activity_kind = "reply".into();
    } else if !last.prompt.is_empty() {
        st.phase = Phase::Working;
        st.activity = "reading the prompt".into();
        st.activity_kind = "wait".into();
    }
    st
}
