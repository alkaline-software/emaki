//! A file's text put in its language's standard form when it is saved
//! from the file's pane.
//!
//! Each language by a formatter that is the language's own or the one
//! its people use, at that formatter's defaults: what it does to
//! indentation, spacing and line breaks is its to decide. None is
//! written here.
//!
//! - R is Air's (`posit-dev/air`, the formatter behind Posit's VS Code
//!   extension), built in.
//! - TypeScript, JavaScript, JSON, Markdown and TOML are dprint's
//!   (`dprint/dprint`), its plugins built in as the libraries they are.
//! - The rest are the studio's formatters that are programs
//!   (`editing::FORMATTERS`: Ruff, rustfmt, gofmt, clang-format,
//!   Prettier, shfmt, StyLua), run when the machine has the program,
//!   with the text on its standard input; a file is saved as typed when
//!   it does not.
//!
//! A file that does not parse is left as it is and the reason given.
//! Slow: run off the main thread.

#[cfg(feature = "formatters")]
use std::ops::Range;
use std::path::Path;

use crate::editing::{self, Formatted};

/// A language Settings lists, in one of its two lists.
pub struct Lang {
    /// What `config.json` names it by (`app.format_langs`).
    pub key: &'static str,
    pub name: &'static str,
    /// Whether it is in the list of code, or of documents and data.
    pub code: bool,
    /// A file name of it, for its icon.
    pub file: &'static str,
    /// Whose formatter it is, as Settings names it.
    pub by: &'static str,
    /// The editor's names for it (`files::lang_for_path`).
    langs: &'static [&'static str],
}

pub const LANGS: &[Lang] = &[
    Lang { key: "r", name: "R", code: true, file: "a.R", by: "Air", langs: &["r"] },
    Lang { key: "python", name: "Python", code: true, file: "a.py", by: "Ruff", langs: &["python"] },
    Lang { key: "rust", name: "Rust", code: true, file: "a.rs", by: "rustfmt", langs: &["rust"] },
    Lang { key: "go", name: "Go", code: true, file: "a.go", by: "gofmt", langs: &["go"] },
    Lang { key: "cpp", name: "C and C++", code: true, file: "a.cpp", by: "clang-format", langs: &["c", "cpp"] },
    Lang { key: "bash", name: "Shell", code: true, file: "a.sh", by: "shfmt", langs: &["bash"] },
    Lang { key: "lua", name: "Lua", code: true, file: "a.lua", by: "StyLua", langs: &["lua"] },
    Lang { key: "typescript", name: "TypeScript", code: false, file: "a.ts", by: "dprint", langs: &["typescript", "tsx"] },
    Lang { key: "javascript", name: "JavaScript", code: false, file: "a.js", by: "dprint", langs: &["javascript", "jsx"] },
    Lang { key: "json", name: "JSON", code: false, file: "a.json", by: "dprint", langs: &["json"] },
    Lang { key: "markdown", name: "Markdown", code: false, file: "a.md", by: "dprint", langs: &["markdown"] },
    Lang { key: "toml", name: "TOML", code: false, file: "a.toml", by: "dprint", langs: &["toml"] },
    Lang { key: "css", name: "CSS and SCSS", code: false, file: "a.css", by: "Prettier", langs: &["css", "scss"] },
    Lang { key: "html", name: "HTML and Vue", code: false, file: "a.html", by: "Prettier", langs: &["html", "vue"] },
    Lang { key: "yaml", name: "YAML", code: false, file: "a.yaml", by: "Prettier", langs: &["yaml"] },
    Lang { key: "graphql", name: "GraphQL", code: false, file: "a.graphql", by: "Prettier", langs: &["graphql"] },
];

/// Every language's key: what is formatted before anyone has chosen.
pub fn all_keys() -> Vec<String> {
    LANGS.iter().map(|l| l.key.to_string()).collect()
}

/// The listed language the editor's `lang` is one of.
pub fn listed(lang: &str) -> Option<&'static Lang> {
    LANGS.iter().find(|l| l.langs.contains(&lang))
}

/// Whether a listed language's formatter is built in here.
fn built_in(key: &str) -> bool {
    matches!(key, "r" | "typescript" | "javascript" | "json" | "markdown" | "toml")
}

/// The program a listed language's formatter is, when it is one and is
/// not on this machine: what Settings says of a language it cannot
/// format here.
pub fn missing_program(key: &str) -> Option<&'static str> {
    let lang = LANGS.iter().find(|l| l.key == key)?;
    if built_in(key) {
        return None;
    }
    editing::missing(lang.langs[0])
}

/// `source`, the text of the file at `path` in the editor's `lang`, as
/// its formatter writes it: `Ok(None)` when it is already so, when the
/// language is not one of `on` (keys of `LANGS`), has no formatter, or
/// its formatter is a program this machine does not have; `Err` with
/// the reason when the text cannot be formatted (it does not parse).
pub fn format(lang: &str, path: &Path, source: &str, on: &[String]) -> Result<Option<String>, String> {
    let Some(listed) = listed(lang).filter(|l| on.iter().any(|k| k == l.key)) else { return Ok(None) };
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| listed.file.to_string());
    let formed = match listed.key {
        key if built_in(key) => within_here(key, path, &name, source)?,
        _ => match editing::format(lang, path, source) {
            Formatted::Changed(text) => Some(text),
            Formatted::Same | Formatted::None | Formatted::Missing(_) => None,
            Formatted::Failed(why) => return Err(why),
        },
    };
    Ok(formed.filter(|text| text != source))
}

/// A language's formatter that is built in. Without them (`formatters`) the
/// text is left as it is.
#[cfg(not(feature = "formatters"))]
fn within_here(_: &str, _: &Path, _: &str, _: &str) -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(feature = "formatters")]
fn within_here(key: &str, path: &Path, name: &str, source: &str) -> Result<Option<String>, String> {
    Ok(match key {
        "r" => air(source)?,
        "typescript" | "javascript" => {
            let config = dprint_plugin_typescript::configuration::ConfigurationBuilder::new().build();
            let options = dprint_plugin_typescript::FormatTextOptions { path, extension: None, text: source.to_string(), config: &config, external_formatter: None };
            dprint_plugin_typescript::format_text(options).map_err(|e| first_line(&e.to_string()))?
        }
        // A value a line is no one JSON value, and there is nothing to form.
        // A notebook is laid out as Jupyter lays one out.
        "json" if [".jsonl", ".ndjson", ".ipynb"].iter().any(|ext| name.to_ascii_lowercase().ends_with(ext)) => None,
        "json" => {
            let config = dprint_plugin_json::configuration::ConfigurationBuilder::new().build();
            dprint_plugin_json::format_text(path, source, &config).map_err(|e| first_line(&e.to_string()))?
        }
        // Markdown's own files only. Quarto's and R Markdown's are read
        // as markdown by the editor and are more than it: a formatter
        // that does not know their blocks would rewrite them.
        "markdown" if !name.to_ascii_lowercase().ends_with(".md") => None,
        "markdown" => {
            let config = dprint_plugin_markdown::configuration::ConfigurationBuilder::new().build();
            dprint_plugin_markdown::format_text(source, &config, |_, _, _| Ok(None)).map_err(|e| first_line(&e.to_string()))?.map(|formed| keep_numbers(source, formed))
        }
        "toml" => {
            let config = dprint_plugin_toml::configuration::ConfigurationBuilder::new().build();
            dprint_plugin_toml::format_text(path, source, &config).map_err(|e| first_line(&e.to_string()))?
        }
        _ => None,
    })
}

/// Where the numbers of a markdown text's numbered lists stand, in order,
/// each with where its item ends.
#[cfg(feature = "formatters")]
fn item_numbers(text: &str) -> Vec<(Range<usize>, usize)> {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
    let options = Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut lists = Vec::new();
    let mut out = Vec::new();
    for (event, at) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Start(Tag::List(first)) => lists.push(first.is_some()),
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) if lists.last() == Some(&true) => {
                let start = at.start + text[at.clone()].len() - text[at.clone()].trim_start().len();
                let digits = text[start..].bytes().take_while(u8::is_ascii_digit).count();
                out.push((start..start + digits, at.end));
            }
            _ => {}
        }
    }
    out
}

/// The formatter's text with its lists numbered as the person's are: it
/// counts every list from its first item, and a count begun again in the
/// middle of one was written over. What stands under an item moves by what
/// its number grew, so it is under the item still.
#[cfg(feature = "formatters")]
fn keep_numbers(source: &str, formed: String) -> String {
    let (was, is) = (item_numbers(source), item_numbers(&formed));
    if was.len() != is.len() {
        return formed;
    }
    // What goes and what comes, by places of the formatter's text.
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for ((old, _), (new, end)) in was.iter().zip(&is) {
        let (number, there) = (&source[old.clone()], &formed[new.clone()]);
        if number == there || number.is_empty() || there.is_empty() {
            continue;
        }
        edits.push((new.clone(), number.to_string()));
        let column = new.start - formed[..new.start].rfind('\n').map_or(0, |i| i + 1);
        for (line, _) in formed[new.end..*end].match_indices('\n') {
            let at = new.end + line + 1 + column;
            let spaces = formed.get(at..).map_or(0, |t| t.bytes().take_while(|b| *b == b' ').count());
            match number.len().checked_sub(there.len()) {
                _ if spaces == 0 => {}
                Some(more) => edits.push((at..at, " ".repeat(more))),
                None => edits.push((at..at + spaces.min(there.len() - number.len()), String::new())),
            }
        }
    }
    edits.sort_by_key(|(r, _)| (r.start, r.end));
    let mut out = formed;
    for (r, put) in edits.into_iter().rev() {
        out.replace_range(r, &put);
    }
    out
}

/// Where a caret at `at` of `old` goes in `new`, the same words formed anew:
/// by the character it stands beside, found through what of the text the
/// formatter left as it was.
pub fn carry_caret(old: &str, new: &str, at: usize) -> usize {
    let at = (0..=at.min(old.len())).rev().find(|i| old.is_char_boundary(*i)).unwrap_or(0);
    let start = |text: &str, line: usize| text.split_inclusive('\n').take(line).map(str::len).sum::<usize>();
    let line = old[..at].matches('\n').count();
    let (was, is): (Vec<&str>, Vec<&str>) = (old.split('\n').collect(), new.split('\n').collect());
    for op in similar::capture_diff_slices(similar::Algorithm::Myers, &was, &is) {
        let (tag, a, b) = op.as_tag_tuple();
        if !a.contains(&line) {
            continue;
        }
        if tag == similar::DiffTag::Equal {
            return start(new, b.start + line - a.start) + at - start(old, line);
        }
        let (from, to) = (start(old, a.start), start(new, b.start));
        let (old, new) = (&old[from..start(old, a.end)], &new[to..start(new, b.end)]);
        return to + within(old, new, at - from);
    }
    at.min(new.len())
}

/// `carry_caret` in the lines that were formed anew, by their characters that
/// are no space.
fn within(old: &str, new: &str, at: usize) -> usize {
    let marks = |text: &str| -> Vec<(usize, char)> { text.char_indices().filter(|(_, c)| !c.is_whitespace()).collect() };
    let (was, is) = (marks(old), marks(new));
    let before = was.partition_point(|(i, _)| *i < at);
    let chars = |marks: &[(usize, char)]| marks.iter().map(|m| m.1).collect::<Vec<_>>();
    let mut to = before.min(is.len());
    // Very long lines are gone by the count alone.
    if was.len() < 50_000 && is.len() < 50_000 {
        for op in similar::capture_diff_slices(similar::Algorithm::Myers, &chars(&was), &chars(&is)) {
            let (tag, a, b) = op.as_tag_tuple();
            if before >= a.start && before <= a.end {
                to = if tag == similar::DiffTag::Equal { b.start + before - a.start } else if before == a.end { b.end } else { b.start };
                break;
            }
        }
    }
    // Before a character, where the caret stood right before it; else after
    // the one it followed.
    let touches = old[at..].starts_with(|c: char| !c.is_whitespace()) && !old[..at].ends_with(|c: char| !c.is_whitespace());
    match (touches, to.checked_sub(1).and_then(|i| is.get(i)), is.get(to)) {
        (true, _, Some((i, _))) | (false, None, Some((i, _))) => *i,
        (_, Some((i, c)), _) => i + c.len_utf8(),
        _ => new.len(),
    }
}

#[cfg(feature = "formatters")]
fn air(source: &str) -> Result<Option<String>, String> {
    let parse = air_r_parser::parse(source, air_r_parser::RParserOptions::default());
    if parse.has_error() {
        return Err("it does not parse as R".to_string());
    }
    let formatted = air_r_formatter::format_node(air_r_formatter::context::RFormatOptions::default(), &parse.syntax()).map_err(|e| e.to_string())?;
    Ok(Some(formatted.print().map_err(|e| e.to_string())?.into_code()))
}

/// A formatter's reason, as one line of it.
#[cfg(feature = "formatters")]
fn first_line(why: &str) -> String {
    why.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("it does not parse").chars().take(160).collect()
}

#[cfg(all(test, feature = "formatters"))]
mod tests {
    use super::*;

    #[test]
    fn a_listed_program_is_the_studios_formatter_of_each_of_its_languages() {
        for lang in LANGS.iter().filter(|l| !built_in(l.key)) {
            for name in lang.langs {
                let f = editing::formatter(name).unwrap_or_else(|| panic!("{name} has no formatter"));
                assert_eq!(f.by, lang.by, "{name}");
            }
        }
    }

    #[test]
    fn the_caret_stays_by_its_words() {
        for (old, new) in [
            ("f<-function(x){x+1}\n中<-'日志'\ny<-c(1,2,\n3)\nzz<-5|6\n", "f <- function(x) {\n  x + 1\n}\n中 <- '日志'\ny <- c(1, 2, 3)\nzz <- 5|6\n"),
            ("a<-1|\nb<-2\n", "a <- 1|\nb <- 2\n"),
            ("|a<-1\n", "|a <- 1\n"),
            ("x = [\n1,|\n]\n", "x = [1|]\n"),
            ("same\nli|ne\n", "same\nli|ne\n"),
            ("* one\n* two|\n", "- one\n- two|\n"),
            ("if(a){\n|b}\n", "if (a) {\n  |b\n}\n"),
        ] {
            let (at, want) = (old.find('|').unwrap(), new.find('|').unwrap());
            let (old, new) = (old.replace('|', ""), new.replace('|', ""));
            assert_eq!(carry_caret(&old, &new, at), want, "{old:?}");
        }
    }

    #[test]
    fn a_file_of_a_value_a_line_is_left_as_typed() {
        for name in ["a.jsonl", "a.NDJSON"] {
            assert_eq!(format("json", Path::new(name), "{\"a\":1}\n{\"b\":2}\n", &all_keys()), Ok(None));
        }
    }

    #[test]
    fn a_language_turned_off_is_left_as_typed() {
        assert_eq!(format("r", Path::new("a.R"), "x<-1\n", &[]), Ok(None));
        assert_eq!(format("r", Path::new("a.R"), "x<-1\n", &all_keys()), Ok(Some("x <- 1\n".to_string())));
        assert!(format("r", Path::new("a.R"), "x <- (\n", &all_keys()).is_err());
    }

    #[test]
    fn a_list_keeps_the_numbers_it_was_given() {
        let formed = |text: &str| format("markdown", Path::new("a.md"), text, &all_keys()).unwrap().unwrap_or_else(|| text.to_string());
        assert_eq!(formed("w:\n\n1. a\n2. b\n1. c\n2. d\n"), "w:\n\n1. a\n2. b\n1. c\n2. d\n");
        assert_eq!(formed("1. a\n1. b\n2. c\n"), "1. a\n1. b\n2. c\n");
        assert_eq!(formed("- x\n\n3. a\n9. b\n"), "- x\n\n3. a\n9. b\n");
        // A wider number, and what is under it, a list of its own too.
        let wide = "1. a\n10. b\n\n    under\n\n    1. x\n    1. y\n    7. z\n";
        assert_eq!(formed(wide), wide);
        let narrow = "10. a\n1. b\n   - under\n";
        assert_eq!(formed(narrow), narrow);
        assert_eq!(formed("> 1. a\n> 10. b\n>\n>     c\n"), "> 1. a\n> 10. b\n>\n>     c\n");
    }
}
