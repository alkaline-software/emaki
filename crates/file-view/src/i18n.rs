//! The panes' words in the window's language, which the product sets
//! (`set`). English is the key: `locales/words.json` holds, for each English
//! phrase, its every other language, and a phrase not there is drawn in
//! English. A product with a table of its own asks this one for what its own
//! lacks (`has`), so no phrase is in both.

use std::collections::HashMap;
use std::sync::RwLock;

/// The languages the panes speak besides English: the code in the table and
/// the toolkit's own code for it.
pub const LANGS: &[(&str, &str)] = &[("zh-Hans", "zh-CN"), ("zh-Hant", "zh-TW"), ("ja", "ja"), ("ko", "ko"), ("fr", "fr"), ("de", "de"), ("es", "es")];

const TABLE: &str = include_str!("../locales/words.json");

/// The language in use and its words. It changes when the person picks
/// another, so it is read at every phrase; the words are `'static`, kept
/// for the process's life.
static WORDS: RwLock<Option<(&'static str, HashMap<&'static str, &'static str>)>> = RwLock::new(None);

/// The panes' language from now on, by its code (English for one they do not
/// speak), and the toolkit's with it.
pub fn set(code: &str) {
    let known = LANGS.iter().find(|(c, _)| *c == code);
    gpui_component::set_locale(known.map_or("en", |(_, t)| t));
    let lang = known.map_or("en", |(c, _)| c);
    if let Ok(mut words) = WORDS.write() {
        *words = Some((lang, words_for(lang)));
    }
}

/// The language in use, by its code in the table.
pub fn lang() -> &'static str {
    WORDS.read().ok().and_then(|w| w.as_ref().map(|(l, _)| *l)).unwrap_or("en")
}

fn table() -> HashMap<&'static str, HashMap<&'static str, &'static str>> {
    serde_json::from_str(TABLE).expect("locales/words.json is the table")
}

fn words_for(lang: &str) -> HashMap<&'static str, &'static str> {
    if lang == "en" {
        return HashMap::new();
    }
    table().into_iter().filter_map(|(en, all)| all.get(lang).map(|w| (en, *w))).collect()
}

/// Whether a phrase is in the panes' table.
pub fn has(en: &str) -> bool {
    static KEYS: std::sync::LazyLock<std::collections::HashSet<&'static str>> = std::sync::LazyLock::new(|| table().into_keys().collect());
    KEYS.contains(en)
}

/// A phrase in the language in use: a literal in the code, or a phrase
/// the core hands the window (each such list is named in the test). One that
/// says two things is two phrases, the second with what it is of after a bar,
/// which is never shown: a chart's `Line`, a drawn `Line|shape`.
pub fn t(en: &str) -> &str {
    WORDS.read().ok().and_then(|w| w.as_ref().and_then(|(_, words)| words.get(en).copied())).unwrap_or_else(|| en.split_once('|').map_or(en, |(said, _)| said))
}

/// A phrase with its blanks filled: `{name}` in it, in either language,
/// takes its value.
pub fn tf(en: &str, values: &[(&str, &dyn std::fmt::Display)]) -> String {
    let mut s = t(en).to_string();
    for (name, value) in values {
        s = s.replace(&format!("{{{name}}}"), &value.to_string());
    }
    s
}

/// A count with its noun: `one` or `many` in English (`"{n} prompt"`,
/// `"{n} prompts"`), by the language's own rule for which, then put in
/// that language with `{n}` filled.
pub fn count(n: usize, one: &str, many: &str) -> String {
    // French takes the singular for none and one; the others here use
    // one for one alone, or have no plural.
    let single = if lang() == "fr" { n <= 1 } else { n == 1 };
    tf(if single { one } else { many }, &[("n", &n)])
}

/// A phrase kept somewhere other than where it is drawn (a constant, a
/// list of choices), marked for the table and for the test that reads
/// the sources. It is drawn through `t` where it is shown.
pub const fn phrase(en: &'static str) -> &'static str {
    en
}

/// A count with its thousands set apart as the person's language sets
/// them: 1257 is "1,257", "1.257" in German and Spanish, "1 257" in French.
pub fn thousands(n: usize) -> String {
    let mark = match lang() {
        "de" | "es" => '.',
        "fr" => '\u{202f}',
        _ => ',',
    };
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (ix, c) in digits.chars().enumerate() {
        if ix > 0 && (digits.len() - ix) % 3 == 0 {
            out.push(mark);
        }
        out.push(c);
    }
    out
}

/// Every phrase a crate's sources ask for, for its test: each `t("…")`,
/// `tf("…"`, `phrase("…")` and `count(…, "…", "…")` in them.
pub fn asked(src: &str) -> Vec<String> {
    let (mut asked, mut folders) = (Vec::new(), vec![std::path::PathBuf::from(src)]);
    while let Some(dir) = folders.pop() {
        for path in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if path.is_dir() {
                folders.push(path);
            } else {
                // A source up to its tests, less its comments.
                let src = std::fs::read_to_string(&path).unwrap_or_default();
                let src = src.split("#[cfg(test)]\nmod tests").next().unwrap_or_default();
                asked_in(&src.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n"), &mut asked);
            }
        }
    }
    asked
}

/// The phrases a source asks for: the literal first argument of each
/// `t(`, `tf(` and `phrase(`, and both of `count(`'s.
fn asked_in(src: &str, asked: &mut Vec<String>) {
    for call in ["t", "tf", "count", "phrase"] {
        let opener = format!("{call}(");
        let mut from = 0;
        while let Some(at) = src[from..].find(&opener).map(|i| i + from) {
            from = at + opener.len();
            // A call of its own, not the end of another name.
            if src[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
                continue;
            }
            let rest = &src[from..];
            if call == "count" {
                // count(n, "one", "many"): the two literals after the
                // number, which may itself hold calls (`x.len()`).
                let mut depth = 0;
                let Some(comma) = rest.char_indices().find_map(|(i, c)| {
                    match c {
                        '(' | '[' => depth += 1,
                        ')' | ']' if depth == 0 => return Some(None),
                        ')' | ']' => depth -= 1,
                        ',' if depth == 0 => return Some(Some(i)),
                        _ => {}
                    }
                    None
                }).flatten() else { continue };
                let mut after = rest[comma + 1..].trim_start();
                for _ in 0..2 {
                    let Some(lit) = after.strip_prefix('"') else { break };
                    let Some(end) = literal_end(lit) else { break };
                    asked.push(unescape(&lit[..end]));
                    after = lit[end + 1..].trim_start().trim_start_matches(',').trim_start();
                }
            } else if let Some(lit) = rest.strip_prefix('"') {
                if let Some(end) = literal_end(lit) {
                    asked.push(unescape(&lit[..end]));
                }
            }
        }
    }
}

/// Where a string literal's body ends: the first quote not escaped.
fn literal_end(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return Some(i),
            _ => i += 1,
        }
    }
    None
}

fn unescape(s: &str) -> String {
    s.replace("\\\"", "\"").replace("\\n", "\n").replace("\\\\", "\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The blanks of a phrase, `{name}` each, in order of name.
    fn blanks(s: &str) -> Vec<String> {
        let mut b: Vec<String> = s.split('{').skip(1).filter_map(|p| p.split_once('}').map(|(n, _)| n.to_string())).collect();
        b.sort();
        b
    }

    /// Every phrase in the table is there in every language, with the
    /// same blanks as its English.
    #[test]
    fn every_phrase_is_in_every_language() {
        for (en, all) in table() {
            for (lang, _) in LANGS {
                let w = all.get(lang).unwrap_or_else(|| panic!("{en:?} has no {lang}"));
                assert_eq!(blanks(w), blanks(en), "{en:?} in {lang}: {w:?}");
            }
            assert_eq!(all.len(), LANGS.len(), "{en:?} has a language not in LANGS");
        }
    }

    /// What tells two phrases apart is never shown.
    #[test]
    fn what_a_phrase_is_of_is_not_shown() {
        assert_eq!(t("Line|shape"), "Line");
        for (en, all) in table() {
            assert!(en.matches('|').count() < 2 && !all.values().any(|w| w.contains('|')), "{en:?}");
        }
    }

    /// Every phrase the panes ask for is in the table, and every phrase in
    /// the table is asked for.
    #[test]
    fn every_phrase_asked_for_is_in_the_table() {
        let table = table();
        let mut asked = asked(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
        // The words the core hands the window: the kinds' names that are
        // words, the languages writing is checked in, the formatters'.
        let named = file_core::kinds::KINDS.iter().map(|k| k.name).chain(file_core::check::LANGUAGES.iter().map(|l| l.1)).chain(file_core::format::LANGS.iter().map(|l| l.name));
        asked.extend(named.filter(|n| table.contains_key(n)).map(str::to_string));
        let missing: Vec<&String> = asked.iter().filter(|p| !p.is_empty() && !table.contains_key(p.as_str())).collect();
        assert!(missing.is_empty(), "not in locales/words.json: {missing:#?}");
        let unused: Vec<&&str> = table.keys().filter(|k| !asked.iter().any(|a| a == *k)).collect();
        assert!(unused.is_empty(), "in locales/words.json but never asked for: {unused:#?}");
    }
}
