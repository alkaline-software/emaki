//! A code block's language as a mark: its icon, its name and its color.
//! The icon is the one the language's files wear (`icons::files`), in one
//! ink, the color the language is known by. A language the app does not know
//! gets the plain code mark in gray and its word with a capital.

use gpui::SharedString;

/// How a language is shown at a code block's head.
pub struct Lang {
    /// The icon's path among the assets.
    pub icon: SharedString,
    pub name: String,
    /// The language's color, as its icon draws it.
    pub rgb: u32,
}

/// The mark for a fence's language word, as written after the fence
/// (`python`, `py`, `{r}`), case folded; a Quarto chunk's braces and
/// options are dropped.
pub fn of(word: &str) -> Lang {
    let inner = word.trim().strip_prefix('{').map(|w| w.trim_end_matches('}')).unwrap_or(word.trim());
    let word = inner.trim_start_matches('=').split(|c: char| c == ',' || c.is_whitespace()).next().unwrap_or("").trim().to_ascii_lowercase();
    let (mark, name, rgb) = match word.as_str() {
        "r" => ("r", "R", 0x276dc3),
        "python" | "py" => ("python", "Python", 0x3776ab),
        "julia" | "jl" => ("julia", "Julia", 0x9558b2),
        "ojs" | "js" | "javascript" | "node" | "jsx" => ("javascript", "JavaScript", 0xdeb800),
        "ts" | "typescript" | "tsx" => ("typescript", "TypeScript", 0x3178c6),
        "mermaid" => ("mermaid", "Mermaid", 0xe64678),
        "dot" | "graphviz" => ("graphviz", "Graphviz", 0x276dc3),
        "bash" | "sh" | "zsh" | "shell" | "console" => ("bash", "Bash", 0x4eaa25),
        "sql" | "postgres" | "postgresql" | "sqlite" | "mysql" => ("sql", "SQL", 0x4169e1),
        "html" => ("html", "HTML", 0xe34f26),
        "xml" | "svg" => ("xml", "XML", 0xe37933),
        "css" => ("css", "CSS", 0x1572b6),
        "scss" | "sass" => ("sass", "SCSS", 0xcf649a),
        "less" => ("less", "Less", 0x4a76b8),
        "latex" | "tex" => ("latex", "LaTeX", 0x008080),
        "typst" => ("typst", "Typst", 0x239dad),
        "stata" => ("stata", "Stata", 0x1a5dad),
        "rust" | "rs" => ("rust", "Rust", 0xce422b),
        "c" | "h" => ("c", "C", 0x5569b4),
        "cpp" | "c++" | "cc" | "hpp" | "rcpp" => ("cpp", "C++", 0x00599c),
        "go" | "golang" => ("go", "Go", 0x00add8),
        "java" => ("java", "Java", 0xb07219),
        "kotlin" | "kt" => ("kotlin", "Kotlin", 0x7f52ff),
        "swift" => ("swift", "Swift", 0xf05138),
        "md" | "markdown" | "asis" => ("markdown", "Markdown", 0x787c84),
        "quarto" | "qmd" => ("quarto", "Quarto", 0x75aadb),
        "" => ("code", "", 0x787c84),
        // A notebook's cell passed on as it is, and no camera's file.
        "raw" => ("code", "Raw", 0x787c84),
        // Any other the app knows the files of: their icon, in its color.
        other => {
            let lang = if icons::files::of_lang(other).is_some() { other } else { file_core::files::lang_for_path(&format!("a.{other}")) };
            let mark = icons::files::of_lang(lang).unwrap_or("code");
            let kind = file_core::kinds::KINDS.iter().find(|k| k.key == lang || k.exts.contains(&other));
            let name = kind.map(|k| k.name).or_else(|| file_core::grammars::named(lang).map(|g| g.name));
            let mut chars = word.chars();
            let first = chars.next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default();
            return Lang { icon: icon(mark), name: name.map_or_else(|| format!("{first}{}", chars.as_str()), String::from), rgb: ink(mark).unwrap_or(0x787c84) };
        }
    };
    Lang { icon: icon(mark), name: name.to_string(), rgb }
}

/// The color an icon is drawn in, for a light page.
fn ink(mark: &str) -> Option<u32> {
    let file = icons::load(&icon(mark)).filter(|_| mark != "code")?;
    let text = std::str::from_utf8(&file).ok()?;
    let at = text.find("=\"#")? + 3;
    u32::from_str_radix(text.get(at..at + 6)?, 16).ok()
}

fn icon(mark: &str) -> SharedString {
    format!("{ICONS}/{mark}.svg").into()
}

/// Where the marks are: drawn as masks, so either appearance's do.
pub const ICONS: &str = "files/light";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_is_known_by_its_fence_word_or_its_chunk() {
        assert_eq!(of("python").name, "Python");
        assert_eq!(of("py").icon, "files/light/python.svg");
        assert_eq!(of("{r setup, echo=FALSE}").name, "R");
        assert_eq!(of("Bash").rgb, 0x4eaa25);
        assert_eq!(of("ts").name, "TypeScript");
        // One with a line of its own, one known by its files, and none.
        for (word, name, icon) in [("kt", "Kotlin", "kotlin"), ("ts", "TypeScript", "typescript"), ("haskell", "Haskell", "haskell"), ("hs", "Haskell", "haskell"), ("gleam", "Gleam", "gleam"), ("toml", "TOML", "toml"), ("whatever", "Whatever", "code")] {
            let l = of(word);
            assert_eq!((l.name.as_str(), l.icon.as_ref()), (name, format!("files/light/{icon}.svg").as_str()), "{word}");
            assert!(icon == "code" || l.rgb != 0x787c84, "{word}");
        }
        for word in ["r", "py", "jl", "js", "mermaid", "dot", "sh", "sql", "html", "css", "tex", "typst", "stata", "rs", "c", "cpp", "go", "java", "swift", "md", "qmd", "", "other"] {
            assert!(icons::load(&of(word).icon).is_some(), "{word}");
        }
        assert_eq!(of("").name, "");
    }
}
