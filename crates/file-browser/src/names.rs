//! What a thing with names in several languages is found by: a font here, and
//! whatever else a list has by a name of its own writing. One search for every
//! list, so a name typed in any of them is found the same way.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

/// What a family is found by: its names, and how those in Chinese sound.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Finds {
    names: Vec<String>,
    sounds: Vec<String>,
}

impl Finds {
    pub fn of<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        let mut out = Finds::default();
        for name in names {
            let name_folded = fold(name);
            if name_folded.is_empty() || out.names.contains(&name_folded) {
                continue;
            }
            out.names.push(name_folded);
            if name.chars().any(han) {
                out.sounds.extend(sounds(name));
            }
        }
        out
    }

    /// How well `asked`, folded, finds it: 0 is best.
    fn rank(&self, asked: &str) -> Option<u8> {
        if self.names.iter().any(|n| n.starts_with(asked)) {
            return Some(0);
        }
        if self.names.iter().any(|n| n.contains(asked)) {
            return Some(1);
        }
        self.sounds.iter().any(|n| n.starts_with(asked)).then_some(2)
    }

    /// The same of all that was typed: as one name, or each of its words somewhere in it.
    pub fn found(&self, typed: &str) -> Option<u8> {
        let whole = fold(typed);
        if whole.is_empty() {
            return Some(0);
        }
        self.rank(&whole).or_else(|| typed.split_whitespace().map(|w| self.rank(&fold(w)).or_else(|| self.names.iter().any(|n| n.contains(&fold(w))).then_some(3))).try_fold(3u8, |most, r| r.map(|r| most.max(r))))
    }
}

fn han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')
}

/// A name as it is looked for: in small letters, in simplified characters, in letters of the plain width, and with no space or mark between them.
fn fold(name: &str) -> String {
    let simple = if name.chars().any(han) { transformed(name, "Hant-Hans") } else { None };
    let plain = |c: char| match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        _ => c,
    };
    simple.as_deref().unwrap_or(name).chars().map(plain).filter(|c| !c.is_whitespace() && !matches!(c, '-' | '_' | '.' | '\'')).flat_map(char::to_lowercase).collect()
}

/// How a Chinese name sounds, whole and by its first letters.
fn sounds(name: &str) -> Vec<String> {
    let Some(said) = transformed(name, "Any-Latin; Latin-ASCII") else { return Vec::new() };
    // A figure goes on after its word, and stays with the first letters.
    let first: String = said.split_whitespace().flat_map(|w| w.chars().enumerate().filter(|(i, c)| *i == 0 || c.is_ascii_digit()).map(|(_, c)| c)).collect();
    vec![fold(&said), fold(&first)]
}

/// Whether something of these names is one that was typed for. What each is found by is worked out once.
pub fn goes_by(names: &[&str], typed: &str) -> bool {
    static KNOWN: LazyLock<Mutex<HashMap<String, Arc<Finds>>>> = LazyLock::new(Default::default);
    let finds = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).entry(names.join("\n")).or_insert_with(|| Arc::new(Finds::of(names.iter().copied()))).clone();
    finds.found(typed).is_some()
}

/// Words by one of the system's changes of letters, named as ICU names them: `Hant-Hans`, `Any-Latin; Latin-ASCII`.
#[cfg(target_os = "macos")]
pub fn transformed(words: &str, by: &str) -> Option<String> {
    use objc2::rc::Retained;
    use objc2_foundation::NSString;
    let (words, by) = (NSString::from_str(words), NSString::from_str(by));
    // SAFETY: a method of a string that takes two values and answers with a new one, or none.
    let made: Option<Retained<NSString>> = unsafe { objc2::msg_send![&*words, stringByApplyingTransform: &*by, reverse: false] };
    made.map(|m| m.to_string())
}

#[cfg(not(target_os = "macos"))]
pub fn transformed(_words: &str, _by: &str) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_found_in_either_language_and_with_no_space() {
        let font = ["LXGW WenKai", "霞鹜文楷"];
        for typed in ["", "文楷", "霞鹜 文楷", "lxgw", "wenkai lx", "LXGWWen"] {
            assert!(goes_by(&font, typed), "{typed}");
        }
        assert!(!goes_by(&font, "宋"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_chinese_name_is_found_by_its_sound_and_in_either_hand() {
        for typed in ["霞鶩", "xiawuwenkai", "xia wu", "xwwk"] {
            assert!(goes_by(&["LXGW WenKai", "霞鹜文楷"], typed), "{typed}");
        }
    }
}
