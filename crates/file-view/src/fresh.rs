//! A file begun: the kinds there are to begin, whether one can be begun
//! under a name, and what an empty one of each kind holds. A file is given
//! its place first and written there, and only then opened, so what is
//! typed in it always has somewhere to be saved.

use std::path::Path;

use file_core::kinds::{self, Group};

use crate::i18n::{phrase, t};

/// A group of kinds, as the menu for a new file has them: which it is, its
/// icon, and those begun most, each its name and what its file is called
/// (`*.py`, or the whole of a name). All of a group are in the card its last
/// row opens (`every`).
pub struct Menu {
    pub group: Group,
    pub icon: &'static str,
    pub kinds: &'static [(&'static str, &'static str)],
}

pub const MENUS: &[Menu] = &[
    Menu { group: Group::Office, icon: "icons/briefcase.svg", kinds: &[("Word", "*.docx"), ("Excel", "*.xlsx"), ("PowerPoint", "*.pptx")] },
    Menu { group: Group::Documents, icon: "icons/file-text.svg", kinds: &[("Markdown", "*.md"), (phrase("Plain Text"), "*.txt"), ("LaTeX", "*.tex"), ("Quarto", "*.qmd"), ("Typst", "*.typ")] },
    Menu { group: Group::Data, icon: "icons/file-table.svg", kinds: &[("CSV", "*.csv"), ("JSON", "*.json"), ("XML", "*.xml"), ("Parquet", "*.parquet"), ("TSV", "*.tsv")] },
    Menu { group: Group::Code, icon: "icons/file-code.svg", kinds: &[("Python", "*.py"), ("JavaScript", "*.js"), ("TypeScript", "*.ts"), ("Java", "*.java"), ("R", "*.R")] },
    Menu { group: Group::Scripts, icon: "icons/terminal.svg", kinds: &[("Shell", "*.sh"), ("SQL", "*.sql"), ("PowerShell", "*.ps1"), ("Make", "Makefile"), ("Docker", "Dockerfile")] },
    Menu { group: Group::Web, icon: "icons/globe.svg", kinds: &[("HTML", "*.html"), ("CSS", "*.css"), ("SCSS", "*.scss"), ("Vue", "*.vue"), ("Svelte", "*.svelte")] },
    Menu { group: Group::Config, icon: "icons/adjustments-horizontal.svg", kinds: &[("YAML", "*.yaml"), ("TOML", "*.toml"), ("INI", "*.ini"), (phrase("Environment"), ".env"), ("Terraform", "*.tf")] },
];

/// The icon of a group of kinds, the same wherever the group is named.
pub fn group_icon(group: Group) -> &'static str {
    MENUS.iter().find(|m| m.group == group).map_or("", |m| m.icon)
}

/// The name of a group of kinds.
pub fn group_name(group: Group) -> &'static str {
    match group {
        Group::Office => "Office",
        Group::Documents => phrase("Documents"),
        Group::Data => phrase("Data"),
        Group::Code => phrase("Code"),
        Group::Scripts => phrase("Scripts"),
        Group::Web => phrase("Web"),
        Group::Config => phrase("Configuration"),
    }
}

/// Office's kinds, each program's own first and the rest by their letters.
const WORD: &[&str] = &["docx", "doc", "docm", "dotm", "dotx", "odt", "rtf"];
const EXCEL: &[&str] = &["xlsx", "xls", "ods", "xlsb", "xlsm", "xlt", "xltm", "xltx"];
const POWERPOINT: &[&str] = &["pptx", "ppt", "potm", "potx", "pps", "ppsm", "ppsx", "pptm"];

/// A tile of the card of all kinds.
pub struct Tile {
    pub name: &'static str,
    pub file: String,
    /// What is under its name: its extensions, or the whole of a name.
    pub exts: String,
    /// What it is saved as, for a kind that is read and not written: there
    /// is no beginning one.
    pub instead: Option<&'static str>,
}

/// Every type of a group, under a heading where it has several parts.
pub fn every(group: Group) -> Vec<(Option<&'static str>, Vec<Tile>)> {
    if group == Group::Office {
        let part = |name: &'static str, exts: &[&'static str], opens: fn(&str) -> Option<bool>| {
            let tile = |e: &&'static str| Tile { name: office_name(e), file: format!("*.{e}"), exts: format!(".{e}"), instead: (opens(e) != Some(true)).then(|| exts[0]) };
            (Some(name), exts.iter().map(tile).collect())
        };
        return vec![part("Word", WORD, crate::word::opens), part("Excel", EXCEL, crate::sheet::opens), part("PowerPoint", POWERPOINT, crate::deck::opens)];
    }
    let tile = |t: kinds::Type| Tile { name: t.name, exts: t.shown(), file: t.file, instead: None };
    vec![(None, kinds::types(group).into_iter().map(tile).collect())]
}

/// What a file of Office's is, by its extension.
fn office_name(ext: &str) -> &'static str {
    match ext {
        "docx" => phrase("Document"),
        "xlsx" => phrase("Workbook"),
        "pptx" => phrase("Presentation"),
        "doc" | "xls" | "ppt" => "97–2003",
        "docm" | "xlsm" | "pptm" => phrase("With Macros"),
        "dotx" | "xltx" | "potx" => phrase("Template"),
        "dotm" | "xltm" | "potm" => phrase("Template with Macros"),
        "xlt" => phrase("Template 97–2003"),
        "xlsb" => phrase("Binary Workbook"),
        "ppsx" => phrase("Slide Show"),
        "pps" => phrase("Slide Show 97–2003"),
        "ppsm" => phrase("Slide Show with Macros"),
        "rtf" => phrase("Rich Text"),
        _ => "OpenDocument",
    }
}

fn ext(name: &str) -> String {
    Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Whether a file of this name can be begun: one of a kind that is written
/// here, known by its extension or by the whole of its name (Makefile),
/// the kinds there is an icon and no language for among them (`run.bat`).
pub fn can(name: &str) -> bool {
    let name = name.trim();
    let ext = ext(name);
    if name.contains(['/', '\\', ':']) || !kinds::opens_name(name) {
        return false;
    }
    if let Some(writes) = crate::word::opens(&ext).or(crate::sheet::opens(&ext)).or(crate::deck::opens(&ext)) {
        return writes;
    }
    ext != "pdf" && (kinds::KINDS.iter().any(|k| k.ours && k.exts.contains(&ext.as_str())) || icons::files::known(name))
}

/// What an empty file of this name holds.
fn blank(name: &str) -> Result<Vec<u8>, String> {
    let ext = ext(name);
    if crate::word::opens(&ext).is_some() {
        return wordcraft_engine::io::save_bytes(name, &wordcraft_doc::Document::new());
    }
    if crate::sheet::is_book(&ext) {
        return gridcraft_engine::io::save_bytes(&gridcraft_model::Workbook::new(), name).map_err(|e| e.to_string());
    }
    if crate::deck::opens(&ext).is_some() {
        return crate::deck::blank(&ext);
    }
    if ext == "parquet" {
        return Ok(file_core::parquet_file::write(&file_core::table::Table::new("", ','), true, None)?.0);
    }
    if ext == "ipynb" {
        return Ok(b"{\n \"cells\": [],\n \"metadata\": {},\n \"nbformat\": 4,\n \"nbformat_minor\": 5\n}\n".to_vec());
    }
    Ok(Vec::new())
}

/// An empty file written at `to`, over what the person said may be written
/// over. Off the main thread.
pub fn make(to: &Path) -> Result<(), String> {
    let name = to.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let bytes = std::panic::catch_unwind(|| blank(&name)).unwrap_or_else(|_| Err(t("a part of it could not be read").to_string()))?;
    std::fs::write(to, bytes).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bar over every kind is one row: each icon in it is filled in
    /// and moves as it is chosen.
    #[test]
    fn every_groups_icon_turns() {
        let still: Vec<_> = MENUS.iter().map(|m| m.icon).filter(|icon| !icons::moving::turns(icon)).collect();
        assert!(still.is_empty(), "{still:?}");
    }

    /// Every kind the menu has can be begun under its name, and a name of a
    /// kind that is not written here cannot.
    #[test]
    fn a_name_says_whether_it_can_be_begun() {
        for m in MENUS {
            let all: Vec<Tile> = every(m.group).into_iter().flat_map(|p| p.1).filter(|t| t.instead.is_none()).collect();
            for (name, file) in m.kinds {
                assert!(all.iter().any(|t| t.file == *file && (t.name == *name || m.group == Group::Office)), "{name}, {file}, is not among all of its group");
            }
            for file in all.into_iter().map(|t| t.file) {
                assert!(can(&file.replace('*', "a")), "{file}");
            }
        }
        assert_eq!(MENUS.iter().map(|m| m.group).collect::<Vec<_>>(), Group::ALL);
        for name in ["budget.py", "Notes.MD", "a.b.toml", "Makefile", "talk.ppsx", "a.odt", "x.ipynb", "x.svg", ".gitignore", ".env", "run.bat", "LICENSE", "a.sas"] {
            assert!(can(name), "{name}");
        }
        for name in ["", "notes", "notes.", "a.png", "a.mp4", "a.pdf", "a.zzzz", "a.doc", "a.xls", "a.ppt", "a.odp", "a.zip", "a/b.md", ".md"] {
            assert!(!can(name), "{name}");
        }
    }

    /// Every type a new file is begun as has an icon of its own: one that
    /// has none gets a line in `crates/icons/draw/files.tsv` and its names in
    /// `names.json`.
    #[test]
    fn no_type_wears_the_plain_file() {
        let bare: Vec<_> = Group::ALL.into_iter().flat_map(kinds::types).filter(|t| !icons::files::known(&t.file.replace('*', "a"))).map(|t| t.name).collect();
        assert!(bare.is_empty(), "{bare:?}");
    }

    /// Whatever a file is read as here, it wears that language's icon or one
    /// of its own kind (`Cargo.toml`), never a blank sheet and never the icon
    /// of another language.
    #[test]
    fn a_file_wears_its_own_languages_icon() {
        use icons::files::{id, of_lang};
        use file_core::{files::lang_for_path, grammars::GRAMMARS};
        let mut names: Vec<String> = GRAMMARS.iter().flat_map(|g| g.extensions.iter().map(|e| format!("a.{e}")).chain(g.globs.iter().filter(|n| !n.contains(['/', '{'])).map(|n| n.replace('*', "a")))).collect();
        names.extend(Group::ALL.into_iter().flat_map(kinds::types).flat_map(|t| t.exts.into_iter().map(|e| format!("a.{e}")).chain([t.file.replace('*', "a")])));
        names.extend([".zshrc", ".editorconfig", ".Renviron", "DESCRIPTION", "NAMESPACE", "Podfile", "build.sbt", "dev.Dockerfile", "a.ino", "a.kml", "a.cff", "a.gemspec", "Pipfile"].map(String::from));
        // Whose each icon is: a language's, where its files wear it.
        let whose: std::collections::HashSet<&str> = names.iter().filter_map(|n| of_lang(lang_for_path(n))).collect();
        let mut wrong = Vec::new();
        for name in &names {
            let (id, lang) = (id(name), lang_for_path(name));
            if lang.is_empty() || Some(id) == of_lang(lang) {
                continue;
            }
            // Read as the language it is nearest to, and dressed as its own.
            let near = [("regex", "r"), ("env", "r"), ("debian", "r"), ("git-config", "git"), ("xml", "type-msbuild")].contains(&(lang, id));
            if id == "_file" || (whose.contains(id) && !near) {
                wrong.push(format!("{name}: {id}, read as {lang}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// The card has every kind of Office's file there is to open, each
    /// program's own first and the rest by their letters.
    #[test]
    fn offices_kinds_are_all_there() {
        for (list, opens, first) in [(WORD, crate::word::opens as fn(&str) -> Option<bool>, 2), (EXCEL, crate::sheet::opens, 2), (POWERPOINT, crate::deck::opens, 2)] {
            assert!(list[first..].is_sorted(), "{list:?}");
            assert!(list.iter().all(|e| opens(e).is_some()), "{list:?}");
            for k in kinds::KINDS.iter().filter(|k| k.group == Group::Office) {
                assert!(k.exts.iter().all(|e| opens(e).is_none() || list.contains(e)), "{} of {list:?}", k.key);
            }
        }
    }

    /// An empty file of each kind is one that opens as that kind.
    #[test]
    fn what_is_begun_opens() {
        let dir = std::env::temp_dir().join(format!("file-view-begin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for ext in ["docx", "docm", "rtf", "odt", "xlsx", "xlsm", "pptx", "ppsx", "potx", "csv", "parquet", "md", "ipynb", "py"] {
            let to = dir.join(format!("a.{ext}"));
            make(&to).unwrap_or_else(|e| panic!("{ext}: {e}"));
            if crate::word::opens(ext).is_some() {
                crate::word::read(&to).map(|_| ()).unwrap_or_else(|e| panic!("{ext}: {e}"));
            } else if crate::sheet::opens(ext).is_some() {
                assert!(crate::sheet::read(&to, None).is_ok(), "{ext}");
            } else if crate::deck::opens(ext).is_some() {
                assert!(crate::deck::read(&to).is_ok(), "{ext}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
