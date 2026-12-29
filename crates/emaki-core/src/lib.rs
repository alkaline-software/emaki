//! emaki-core: everything that does not need a window.
//!
//! Copy first, render second. `archive` runs before anything else touches a
//! session so that if rendering fails the bytes are already safe. The model is
//! a pure function of the transcript, so the markdown is regenerable and the
//! app draws the same rounds the file gets.

/// What files are, read and written, the studio's own (`crates/file-core`,
/// one source for every product), by the names the rest of this crate and the
/// window have for it.
pub use file_core::{check, doc_edit, format, formatters, process, web};

pub mod adapters;
pub mod agents;
pub mod archive;
pub mod brief;
pub mod browse;
pub mod build;
pub mod cli;
pub mod antigravity;
pub mod codex;
pub mod config;
pub mod driver;
pub mod explain;
pub mod faces;
pub mod files;
pub mod find;
pub mod fsops;
pub mod git;
pub mod harness;
pub mod json;
pub mod limits;
pub mod model;
pub mod moves;
pub mod options;
pub mod outline;
pub mod packs;
pub mod paths;
pub mod peer;
pub mod pi;
pub mod pty;
pub mod shell_marks;
pub mod redact;
pub mod remote;
pub mod remote_files;
pub mod render_md;
pub mod search;
pub mod shell_said;
pub mod statusline;
pub mod store;
pub mod terminal;
pub mod transcript;
pub mod trash;
pub mod update;
pub mod usage;
pub mod watcher;
pub mod workshop;
pub mod you;

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// A lock's guard, past its poison. A lock a thread of ours shares with
/// the window (a child's reader, the pty's) is whole between any two of
/// its uses, and a panic that poisoned it is no reason to take the
/// window down at its next look.
pub(crate) fn held<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
