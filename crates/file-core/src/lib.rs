//! What the studio's apps know of files with no window: the kinds there are,
//! a text read as markdown, Quarto, LaTeX or Typst and written back, a table
//! and a Parquet file, a formula set, code's language, its editing and its
//! formatters, spelling and grammar, what git has, and what changed on the
//! disk. `file-view` draws it.
//!
//! The crate is one source for every product and names none: a product says
//! once who it is and where it keeps its data (`install`).

use std::path::PathBuf;
use std::sync::OnceLock;

pub mod aptos;
pub mod check;
pub mod coding;
pub mod doc_edit;
pub mod editing;
pub mod export;
pub mod files;
pub mod follow;
pub mod format;
mod formatter_packs;
pub mod formatters;
pub mod git;
mod grammar_packs;
pub mod grammars;
pub mod jupyter;
pub mod kinds;
pub mod latex;
pub mod link_card;
mod look_alike_pack;
pub mod look_alikes;
pub mod math;
pub mod merge;
pub mod notebook;
pub mod notes;
#[cfg(feature = "parquet")]
pub mod parquet_file;
#[cfg(not(feature = "parquet"))]
#[path = "parquet_none.rs"]
pub mod parquet_file;
pub mod pasted;
pub mod paths;
pub mod pdf_marks;
pub mod process;
pub mod quarto;
pub mod shelf;
pub mod signatures;
pub mod table;
pub mod together;
pub mod tongue;
pub mod typst_doc;
pub mod watch;
pub mod web;

/// How the parts that are also in a product with no files to show ask for
/// what is fetched (`editing.rs`, `formatters.rs` and `grammars.rs` are the
/// template's, line for line).
mod update {
    pub(crate) use crate::web::{agent, describe};
}

/// The product this is part of.
#[derive(Clone, Copy)]
pub struct Product {
    /// Its name, as a person reads it.
    pub name: &'static str,
    pub version: &'static str,
    /// Its data folder, asked for at every call: what is fetched, the words
    /// taught and the drafts are kept in it.
    pub root: fn() -> PathBuf,
}

static PRODUCT: OnceLock<Product> = OnceLock::new();

/// Said once, before anything is read or fetched.
pub fn install(product: Product) {
    let _ = PRODUCT.set(product);
}

/// The product, or for a test and a program that said nothing, one that
/// keeps its data where the system throws it away.
pub fn product() -> Product {
    PRODUCT.get().copied().unwrap_or(Product { name: "File Core", version: "0", root: || std::env::temp_dir().join("file-core") })
}

/// `read` on a thread of its own with a stack deep enough for a document
/// nested as far as a parser will go: a LaTeX or Typst file's reading
/// recurses once a level, in the parser under it as well as in ours, and
/// Windows gives a thread a megabyte, where a file of a few hundred
/// levels overflowed it and took the app down. The same on every system.
pub(crate) fn on_deep_stack<T: Send>(read: impl FnOnce() -> T + Send) -> T {
    const STACK: usize = 64 << 20;
    std::thread::scope(|scope| match std::thread::Builder::new().name("file-read".into()).stack_size(STACK).spawn_scoped(scope, read) {
        Ok(reading) => reading.join().unwrap_or_else(|e| std::panic::resume_unwind(e)),
        Err(e) => panic!("a reading thread could not be started: {e}"),
    })
}

/// A lock's guard, past its poison. A lock a thread of ours shares with
/// the window (a child's reader, the pty's) is whole between any two of
/// its uses, and a panic that poisoned it is no reason to take the
/// window down at its next look.
pub(crate) fn held<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
