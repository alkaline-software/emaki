//! (Studio addition.) Grammars compiled to WebAssembly, loaded while the
//! app runs: a language the app does not carry is fetched as a `.wasm`
//! file and registered like any other (`LanguageRegistry::register`). A
//! parser of such a language needs a store of the WebAssembly runtime of
//! its own, which `parser_for` gives it; every parser the highlighter makes
//! is made there.

use anyhow::{Context as _, Result};
use tree_sitter::{Language, Parser};

#[cfg(feature = "tree-sitter-wasm")]
mod runtime {
    use std::sync::{LazyLock, Mutex};

    use tree_sitter::{WasmStore, wasmtime::Engine};

    /// One runtime for every store, as stores of one engine share their
    /// compiled code.
    pub(super) static ENGINE: LazyLock<Engine> = LazyLock::new(Engine::default);

    /// The store languages are loaded into, kept for as long as the app
    /// runs: a language keeps the module it was compiled to.
    pub(super) static LOADER: Mutex<Option<WasmStore>> = Mutex::new(None);

    pub(super) fn store() -> anyhow::Result<WasmStore> {
        WasmStore::new(&ENGINE).map_err(|e| anyhow::anyhow!("{}", e.message))
    }
}

/// A language from its grammar compiled to WebAssembly. `name` is the
/// grammar's own, the one its `tree_sitter_<name>` function is called by.
#[cfg(feature = "tree-sitter-wasm")]
pub fn load_wasm_language(name: &str, bytes: &[u8]) -> Result<Language> {
    let mut loader = runtime::LOADER.lock().map_err(|_| anyhow::anyhow!("the grammar loader is poisoned"))?;
    if loader.is_none() {
        *loader = Some(runtime::store()?);
    }
    let store = loader.as_mut().context("no grammar loader")?;
    store.load_language(name, bytes).map_err(|e| anyhow::anyhow!("{}", e.message))
}

/// A parser set to `grammar`, with a store of the runtime where the grammar
/// is WebAssembly.
pub fn parser_for(grammar: &Language) -> Result<Parser> {
    let mut parser = Parser::new();
    #[cfg(feature = "tree-sitter-wasm")]
    if grammar.is_wasm() {
        parser.set_wasm_store(runtime::store()?).context("parser's wasm store")?;
    }
    parser.set_language(grammar).context("parse set_language")?;
    Ok(parser)
}
