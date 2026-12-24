//! The panel's words, in every language the studio's products have, kept
//! here so that a product carries none of them. The product says which
//! language is in use (`Host::language`).

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::{LazyLock, RwLock};

use chrono::{DateTime, Datelike as _, Local, Utc};

type Table = HashMap<String, HashMap<String, String>>;

static TABLE: LazyLock<Table> = LazyLock::new(|| serde_json::from_str(include_str!("../locales/words.json")).expect("locales/words.json is the table"));

/// Not the main thread's alone: a folder is put in order as it is read.
static LANG: RwLock<&'static str> = RwLock::new("en");

/// Said at each draw, and before anything is put in words.
pub fn speak(lang: &'static str) {
    if lang_now() != lang {
        *LANG.write().unwrap_or_else(|e| e.into_inner()) = lang;
    }
}

fn lang_now() -> &'static str {
    *LANG.read().unwrap_or_else(|e| e.into_inner())
}

pub fn t(en: &'static str) -> &'static str {
    TABLE.get(en).and_then(|all| all.get(lang_now())).map_or(en, |w| w.as_str())
}

/// A phrase with its blanks filled: `{name}` takes its value.
pub fn tf(en: &'static str, values: &[(&str, &dyn Display)]) -> String {
    let mut s = t(en).to_string();
    for (name, value) in values {
        s = s.replace(&format!("{{{name}}}"), &value.to_string());
    }
    s
}

/// A count with its noun, by the language's own rule for one and many.
pub fn count(n: usize, one: &'static str, many: &'static str) -> String {
    let single = if lang_now() == "fr" { n <= 1 } else { n == 1 };
    tf(if single { one } else { many }, &[("n", &n)])
}

const MONTHS: [&str; 12] = [phrase("Jan"), phrase("Feb"), phrase("Mar"), phrase("Apr"), phrase("May"), phrase("Jun"), phrase("Jul"), phrase("Aug"), phrase("Sep"), phrase("Oct"), phrase("Nov"), phrase("Dec")];

/// When something was last changed, in seconds since 1970: the time today,
/// "Oct 2" on another day, with the year once it is not this one.
pub fn day(seconds: i64) -> String {
    let Some(at) = DateTime::<Utc>::from_timestamp(seconds, 0).map(|d| d.with_timezone(&Local)) else { return String::new() };
    let today = Local::now().date_naive();
    if at.date_naive() == today {
        return at.format("%H:%M").to_string();
    }
    let month = t(MONTHS[at.month0() as usize]);
    if at.year() == today.year() {
        tf("{month} {day}", &[("month", &month), ("day", &at.day())])
    } else {
        tf("{month} {day}, {year}", &[("month", &month), ("day", &at.day()), ("year", &at.year())])
    }
}

/// A phrase kept somewhere other than where it is drawn.
pub const fn phrase(en: &'static str) -> &'static str {
    en
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every phrase in the sources is in the table in every language, with
    /// its blanks, and the table has no other.
    #[test]
    fn every_phrase_is_in_every_language() {
        let mut asked = std::collections::BTreeSet::new();
        let mut left = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
        while let Some(at) = left.pop() {
            if at.is_dir() {
                left.extend(std::fs::read_dir(&at).unwrap().flatten().map(|e| e.path()));
                continue;
            }
            let src = std::fs::read_to_string(&at).unwrap();
            for (call, many) in [(concat!("t", "(\""), false), (concat!("tf", "(\""), false), (concat!("phrase", "(\""), false), (concat!("count", "("), true)] {
                for (at, _) in src.match_indices(call) {
                    if src[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let line = src[at..].lines().next().unwrap();
                    let phrases: Vec<&str> = line.split('"').skip(1).step_by(2).take(if many { 2 } else { 1 }).collect();
                    asked.extend(phrases.into_iter().filter(|p| !many || p.contains("{n}")).map(str::to_string));
                }
            }
        }
        let blanks = |s: &str| {
            let mut b: Vec<String> = s.split('{').skip(1).filter_map(|p| p.split_once('}').map(|(n, _)| n.to_string())).collect();
            b.sort();
            b
        };
        for en in &asked {
            let all = TABLE.get(en).unwrap_or_else(|| panic!("{en:?} is not in locales/words.json"));
            for lang in ["zh-Hans", "zh-Hant", "ja", "ko", "fr", "de", "es"] {
                let said = all.get(lang).unwrap_or_else(|| panic!("{en:?} has no {lang}"));
                assert_eq!(blanks(en), blanks(said), "{en:?} in {lang}");
            }
        }
        let never: Vec<&String> = TABLE.keys().filter(|k| !asked.contains(*k)).collect();
        assert!(never.is_empty(), "never asked for: {never:?}");
    }
}
