//! The file's editor's Enter, pairs and comments for its language, from
//! the studio's table (`file_core::editing`, `docs/editor.md`): where a
//! new line starts by the language's indent query over the highlighter's
//! tree, or by the words of the line where the tree is not of the text
//! as it is; the pairs an open closes; the marks of a comment.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gpui_component::highlighter::LanguageRegistry;
use gpui_component::input::{NewLine, NextLine};
use file_core::editing::{self, IndentQuery};

/// The grammars' key of a language as the editor names it
/// (`files::lang_for_path`): two are named their own way here.
pub fn key(lang: &str) -> &str {
    match lang {
        "csharp" => "c-sharp",
        "proto" => "protobuf",
        other => other,
    }
}

/// Each language's indent query, compiled for the grammar the registry
/// has under the editor's name for it: none while it is being compiled,
/// and for good where the grammar does not take it.
static QUERIES: Mutex<Option<HashMap<String, Option<Arc<IndentQuery>>>>> = Mutex::new(None);

/// The compiled indent query of the editor's language `name` (`key` in
/// the grammars), started on a thread of its own the first time it is
/// asked for once the grammar is in the registry: Enter reads the words
/// of the line until it is there.
pub fn indent_query(name: &str, key: &str) -> Option<Arc<IndentQuery>> {
    let mut held = QUERIES.lock().ok()?;
    let queries = held.get_or_insert_with(HashMap::new);
    if let Some(query) = queries.get(name) {
        return query.clone();
    }
    let source = editing::lang(key).map(|l| l.indents).filter(|q| !q.trim().is_empty())?;
    let grammar = LanguageRegistry::singleton().language(name).and_then(|c| c.language)?;
    queries.insert(name.to_string(), None);
    let name = name.to_string();
    std::thread::spawn(move || {
        let query = IndentQuery::new(&grammar, source).ok().map(Arc::new);
        if let Ok(mut held) = QUERIES.lock() {
            held.get_or_insert_with(HashMap::new).insert(name, query);
        }
    });
    None
}

/// What Enter starts in a file of the editor's language `name`, the
/// grammars' `key`, with `unit` one step of indent.
pub fn enter(name: &str, key: &str, line: &NewLine, unit: &str) -> NextLine {
    let tree = line.tree.and_then(|t| t.downcast_ref::<tree_sitter::Tree>());
    let query = tree.and_then(|_| indent_query(name, key));
    let next = editing::enter(key, line.text, line.at, tree.zip(query.as_deref()), unit);
    NextLine { indent: next.indent, close: next.close }
}

/// The pairs an open closes, and those an open typed over a selection
/// goes around it with.
pub fn pairs(key: &str) -> gpui_component::input::AutoPairs {
    gpui_component::input::AutoPairs { closing: editing::pairs(key), surround: editing::surround_pairs(key) }
}

/// The file's language's line comment, and the pair a block comment is
/// between.
pub fn comment_marks(path: &std::path::Path) -> (Option<&'static str>, Option<(&'static str, &'static str)>) {
    // JSON that takes comments is colored as JSON, which has none; three
    // languages have no row of their own in the studio's table.
    let slashes = (Some("//"), Some(("/*", "*/")));
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    match (ext.as_str(), file_core::files::lang_for_path(&path.to_string_lossy())) {
        ("jsonc" | "code-workspace" | "code-snippets", _) => editing::comment_marks("jsonc"),
        ("gradle", _) | (_, "objc") => slashes,
        (_, "vim") => (Some("\""), None),
        (_, lang) => editing::comment_marks(key(lang)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_the_editor_names_has_its_editing() {
        // Objective-C and Vim script have no grammar in the table.
        for lang in ["astro", "bash", "c", "cmake", "cpp", "csharp", "css", "dart", "diff", "elixir", "fortran", "go", "graphql", "haskell", "hcl", "html", "ini", "java", "javascript", "json", "jsx", "julia", "kotlin", "lua", "make", "markdown", "matlab", "nix", "ocaml", "perl", "php", "powershell", "proto", "python", "r", "ruby", "rust", "scala", "scss", "sql", "svelte", "swift", "toml", "tsx", "typescript", "xml", "yaml", "zig", "dockerfile"] {
            assert!(editing::lang(key(lang)).is_some(), "{lang}");
        }
    }

    #[test]
    fn a_file_comments_as_its_language_does() {
        let marks = |name: &str| comment_marks(std::path::Path::new(name));
        for (name, line) in [("a.rs", "//"), ("a.py", "#"), ("a.R", "#"), ("a.sql", "--"), ("a.lua", "--"), ("a.tex", "%"), ("a.yaml", "#"), ("a.toml", "#"), ("Dockerfile", "#"), ("Makefile", "#"), ("a.cs", "//"), ("a.proto", "//"), ("a.typ", "//"), ("a.m", "%"), ("a.clj", ";"), ("a.hs", "--"), ("a.jsonc", "//"), ("a.code-workspace", "//"), (".vimrc", "\""), ("a.vim", "\""), ("build.gradle", "//"), ("a.mm", "//")] {
            assert_eq!(marks(name).0, Some(line), "{name}");
        }
        for (name, block) in [("a.css", ("/*", "*/")), ("a.html", ("<!--", "-->")), ("a.md", ("<!--", "-->")), ("a.qmd", ("<!--", "-->"))] {
            assert_eq!(marks(name).1, Some(block), "{name}");
        }
    }

    /// A grammar carried from its crate is often of another commit than Helix's query: what it does not have is left out, and the rest compiles.
    #[test]
    fn every_carried_language_takes_its_indent_query() {
        crate::look::install_languages();
        let registry = gpui_component::highlighter::LanguageRegistry::singleton();
        let mut bad = Vec::new();
        for name in ["rust", "python", "go", "javascript", "typescript", "tsx", "c", "cpp", "java", "ruby", "lua", "julia", "r", "yaml", "json", "toml", "bash", "html", "css", "php", "swift", "kotlin", "scala", "zig", "elixir", "haskell", "dart", "nix", "ocaml", "hcl", "xml", "matlab", "fortran", "csharp", "proto", "sql", "markdown", "cmake", "make", "graphql", "powershell", "dockerfile", "ini", "svelte", "astro"] {
            let key = key(name);
            let Some(source) = file_core::editing::lang(key).map(|l| l.indents).filter(|q| !q.trim().is_empty()) else { continue };
            let Some(grammar) = registry.language(name).and_then(|c| c.language) else { bad.push(format!("{name}: no grammar")); continue };
            if let Err(e) = file_core::editing::IndentQuery::new(&grammar, source) {
                bad.push(format!("{name}: {e}"));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
