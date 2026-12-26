//! Claude Code: `~/.claude/projects/<mangled-cwd>/<session>.jsonl` plus the
//! subagent and tool-result sidecars beside it.

use std::path::{Path, PathBuf};

use super::Adapter;
use crate::build::build_from_path;
use crate::model::{AgentId, Session};
use crate::options::Catalog;
use crate::paths;
use crate::transcript::{index_claude, peek, SessionRef};

pub struct ClaudeAdapter {
    projects: PathBuf,
}

impl ClaudeAdapter {
    pub fn new() -> Self {
        Self { projects: paths::projects_dir() }
    }

    /// Claude Code's projects copied from a remote (`remote`).
    pub fn at(projects: PathBuf) -> Self {
        Self { projects }
    }
}

/// The listing after a write to `path`, that one session read again and no
/// other. False where the write may be of more than a session listed: they
/// are all to be listed again.
pub fn written(refs: &mut [SessionRef], path: &Path) -> bool {
    let Ok(inside) = path.strip_prefix(paths::projects_dir()) else { return false };
    // What lies beside the transcripts is in no list.
    if inside.components().any(|c| matches!(c.as_os_str().to_str(), Some("subagents" | "tool-results"))) {
        return true;
    }
    let Some(r) = refs.iter_mut().find(|r| r.agent == AgentId::ClaudeCode && !r.kept && r.path == path) else { return false };
    let now = SessionRef { moved: std::mem::take(&mut r.moved), ..peek(path) };
    let same = now.cwd == r.cwd && now.size >= r.size;
    *r = now;
    refs.sort_by(|a, b| b.active.total_cmp(&a.active));
    same
}

impl Default for ClaudeAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl Adapter for ClaudeAdapter {
    fn id(&self) -> AgentId {
        AgentId::ClaudeCode
    }

    fn data_roots(&self) -> Vec<PathBuf> {
        vec![self.projects.clone()]
    }

    fn owns(&self, path: &Path) -> bool {
        if path.extension().map(|e| e != "jsonl").unwrap_or(true) {
            return false;
        }
        let s = path.to_string_lossy();
        // Sidecars are not sessions.
        if s.contains("/subagents/") || s.contains("/tool-results/") {
            return false;
        }
        let in_projects = path.starts_with(&self.projects);
        let in_archive = path.starts_with(paths::archive_dir().join(AgentId::ClaudeCode.archive_subdir()));
        in_projects || in_archive
    }

    fn list(&self, min_size: u64) -> Vec<SessionRef> {
        index_claude(&self.projects, min_size)
    }

    fn peek(&self, path: &Path) -> SessionRef {
        peek(path)
    }

    fn load_path(&self, path: &Path, cwd_hint: &str) -> Session {
        build_from_path(path, cwd_hint)
    }

    fn catalog(&self, cwd: &str) -> Catalog {
        crate::driver::catalog(cwd).unwrap_or_default()
    }
}
