//! What a file or a folder wears, by its name: in a list, a tab, a settings
//! row.
//!
//! `assets/files/` holds them for a light window and a dark one, written by
//! `draw/files.R` from its two tables: Kubai's two-tone icons for what a file
//! holds, marks drawn here on Kubai's grid for the languages, letters on a
//! plate for the rest, and a badge at the lower right for what is special
//! about one. `names.json` says which a name gets, and which a language has;
//! its names are those of Catppuccin's VS Code icon theme
//! (`catppuccin.catppuccin-vsc-icons` 1.26.0, MIT, `NAMES-LICENSE`), with the
//! ones added here.
//!
//! The icons carry their own colors, so they are drawn as pictures (`icon`),
//! not as the one-color masks the window's other icons are.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

use gpui::SharedString;

#[derive(rust_embed::RustEmbed)]
#[folder = "assets/files"]
#[include = "names.json"]
#[include = "**/*.svg"]
struct Files;

pub(crate) fn load(path: &str) -> Option<Cow<'static, [u8]>> {
    Files::get(path.strip_prefix(PREFIX)?).map(|f| f.data)
}

pub(crate) fn list() -> impl Iterator<Item = Cow<'static, str>> {
    Files::iter().map(|p| Cow::Owned(format!("{PREFIX}{p}")))
}

/// Where the icons are served from.
pub const PREFIX: &str = "files/";

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Table {
    file: String,
    folder: String,
    folder_expanded: String,
    file_extensions: HashMap<String, String>,
    file_names: HashMap<String, String>,
    folder_names: HashMap<String, String>,
    folder_names_expanded: HashMap<String, String>,
    /// By a language's name as an editor or a code block has it.
    languages: HashMap<String, String>,
}

static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let bytes = Files::get("names.json").expect("the icon table is built in");
    serde_json::from_slice(&bytes.data).expect("the icon table reads")
});

fn named<'a>(table: &'a HashMap<String, String>, name: &str) -> Option<&'a String> {
    table.get(name).or_else(|| table.get(&name.to_lowercase()))
}

/// The icon a file of this name wears, by its own name (`python`), `_file`
/// for one of no kind known: the whole name first, then its extensions from
/// the longest ("d.ts" before "ts"), then the name less its endings, for what
/// is written before them (`Dockerfile.dev`, `.env.local`).
pub fn id(name: &str) -> &'static str {
    let t = &*TABLE;
    if let Some(id) = named(&t.file_names, name) {
        return id;
    }
    let mut rest = name;
    while let Some((_, ext)) = rest.split_once('.') {
        if let Some(id) = named(&t.file_extensions, ext) {
            return id;
        }
        rest = ext;
    }
    let mut rest = name;
    while let Some((stem, _)) = rest.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()) {
        if let Some(id) = named(&t.file_names, stem) {
            return id;
        }
        rest = stem;
    }
    // Any program's list of what it leaves alone.
    if name.starts_with('.') && name.ends_with("ignore") { &t.file_names[".gitignore"] } else { &t.file }
}

/// The icon a language's files wear, by its name (`python`), or by the
/// extension a code block is opened with (`py`).
pub fn of_lang(lang: &str) -> Option<&'static str> {
    let t = &*TABLE;
    let lang = lang.to_lowercase();
    t.languages.get(&lang).or_else(|| t.file_extensions.get(&lang)).map(String::as_str)
}

/// Whether a file of this name is of a kind there is an icon for. A name that
/// is only an ending (`.md`) is no file of that kind, where one that is a
/// whole name (`.gitignore`) is.
pub fn known(name: &str) -> bool {
    let ending = name.strip_prefix('.').is_some_and(|rest| !rest.contains('.'));
    if ending && !name.ends_with("ignore") && named(&TABLE.file_names, name).is_none() {
        return false;
    }
    id(name) != TABLE.file
}

/// The asset path of the icon a file of this name wears.
pub fn path(name: &str, dark: bool) -> SharedString {
    let id = id(name);
    format!("{PREFIX}{}/{id}.svg", if dark { "dark" } else { "light" }).into()
}

/// The one a folder of this name wears, open or shut.
pub fn folder(name: &str, open: bool, dark: bool) -> SharedString {
    let id = folder_id(name, open);
    format!("{PREFIX}{}/{id}.svg", if dark { "dark" } else { "light" }).into()
}

fn folder_id(name: &str, open: bool) -> &'static str {
    let t = &*TABLE;
    let (names, plain) = if open { (&t.folder_names_expanded, &t.folder_expanded) } else { (&t.folder_names, &t.folder) };
    named(names, name).unwrap_or(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_get_their_icons() {
        for (name, is) in [
            ("main.rs", "rust"), ("Cargo.toml", "cargo"), ("Cargo.lock", "cargo-lock"), ("README.md", "readme"), ("notes.md", "markdown"), ("notes.mkd", "markdown"), ("LICENSE", "license"), ("works.qmd", "quarto"),
            ("trips.parquet", "parquet"), ("Folio.AppImage", "package"), ("renv.lock", "lock"), ("model.rds", "rdata"), ("CLAUDE.md", "claude"), ("AGENTS.md", "agents"),
            // YAML is YAML's whatever it is for, Quarto's own config too.
            ("_quarto.yml", "yaml"),
            (".dockerignore", "docker-ignore"), (".gitignore", "git"), (".anyignore", "git"), ("Dockerfile.dev", "docker"), ("dev.Dockerfile", "docker"), (".env.local", "env"), (".zshrc", "bash"), ("DESCRIPTION", "r"), ("Snakefile", "snakemake"),
            ("no-such.zzzz", "_file"), ("no-such", "_file"), ("", "_file"), (".", "_file"), ("a.", "_file"),
        ] {
            assert_eq!(id(name), is, "{name}");
        }
        assert_eq!((folder_id("scripts", false), folder_id("scripts", true)), ("folder_scripts", "folder_scripts_open"));
        assert_eq!(folder_id("whatever", false), "_folder");
        for (name, is) in [("a.rs", true), (".gitignore", true), (".env", true), ("LICENSE", true), (".md", false), ("", false), ("a.zzzz", false)] {
            assert_eq!(known(name), is, "{name}");
        }
        for (word, is) in [("python", Some("python")), ("py", Some("python")), ("Haskell", Some("haskell")), ("no-such", None), ("", None)] {
            assert_eq!(of_lang(word), is, "{word}");
        }
    }

    /// Every icon the table names is there, in both appearances, and every
    /// one there is named.
    #[test]
    fn the_table_and_the_icons_agree() {
        let t = &*TABLE;
        let ids: std::collections::BTreeSet<&str> = [&t.file_extensions, &t.file_names, &t.folder_names, &t.folder_names_expanded, &t.languages].into_iter().flat_map(|m| m.values()).chain([&t.file, &t.folder, &t.folder_expanded]).map(String::as_str).collect();
        for look in ["light", "dark"] {
            for id in &ids {
                assert!(load(&format!("{PREFIX}{look}/{id}.svg")).is_some(), "{look}/{id}");
            }
        }
        // A folder's badge may wait for a name; a file's icon may be one a
        // window asks for by itself (a code block's).
        let drawn = list().filter(|p| p.starts_with("files/light/")).count();
        assert_eq!(drawn, list().filter(|p| p.starts_with("files/dark/")).count());
    }
}
