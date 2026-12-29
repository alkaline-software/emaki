//! Which language a text is in, for the check of its spelling (`check.rs`), told
//! from the text itself.
//!
//! It is told by paragraph: a French quotation in an English letter is French. A
//! paragraph too short to tell, or doubtful, is in the language of the document,
//! which is the one most of its letters are in; and a document too short to tell
//! is in the language the system is set to. A language there is no check for is
//! named and marked nowhere.
//!
//! A language with variants is told by its words. Colour and centre are written
//! by nobody in America, so the side with more words of its own has the whole
//! document, and the other side's are then marked in it: a text that says colour
//! ten times and color once has one mistake. A text that shows neither is in the
//! system's: the first of its languages that is a variant of this one, else what
//! its region writes.
//!
//! Telling is the system's where it can (`Tell`), and by the commonest short words
//! of the languages there is a check for where it cannot.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};

use crate::check::{self, sides_of_english};

/// The language of some words by its tag (`fr`, `zh-Hans`), and how sure that is,
/// from 0 to 1.
pub type Tell = fn(&str) -> Option<(String, f32)>;

/// What the system is set to: its languages, the first first, and its region.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Here {
    pub languages: Vec<String>,
    pub region: String,
}

/// What a document was found to be in.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    /// Its tag: a key of `check::LANGUAGES` where it is one, `it` or `zh-Hans`
    /// where it is another.
    pub tag: String,
    /// The language it is checked in, one of `check::LANGUAGES`: of a Chinese text
    /// the one its Latin words are in. None for one there is no check of.
    pub check: Option<&'static str>,
    /// Its own words told it; the system's is only what is likely.
    pub found: bool,
}

/// A paragraph is told by itself from so many letters and words on, where the
/// telling is this sure of it.
const LETTERS: usize = 40;
const WORDS: usize = 6;
const SURE: f32 = 0.9;
/// And counts for the document from so few, and so sure.
const SOME_LETTERS: usize = 16;
const SOME_SURE: f32 = 0.6;
/// How much of a paragraph is looked at: more says nothing more.
const ENOUGH: usize = 600;

/// What a paragraph says by itself.
struct Says {
    /// Its language, and how sure.
    tag: String,
    sure: f32,
    /// A sign of Chinese says as much as three letters.
    letters: usize,
    words: usize,
    /// Of its letters, those of Chinese, Japanese and Korean.
    block: usize,
    /// The words only American English has, and only British.
    sides: (u32, u32),
}

impl Says {
    fn alone(&self) -> bool {
        self.letters >= LETTERS && self.words >= WORDS && self.sure >= SURE
    }

    /// Mostly in the writing of one of those three, whose Latin words are another
    /// language's.
    fn is_block(&self) -> bool {
        self.block > 0 && self.block >= self.words
    }
}

/// How many paragraphs are remembered: a document written in is told again at
/// every pause, and only what was written in it is new.
const KEPT: usize = 20_000;

/// What paragraphs said: the newest, and those before them, which go as the newest
/// are as many as are kept. All of one document's own are there at its end,
/// however many: with a bound inside one, a longer one was told whole again at
/// every pause.
#[derive(Default)]
struct Known {
    now: HashMap<u64, Arc<Says>>,
    before: HashMap<u64, Arc<Says>>,
}

impl Known {
    fn get(&mut self, key: u64) -> Option<Arc<Says>> {
        if let Some(had) = self.now.get(&key) {
            return Some(had.clone());
        }
        let had = self.before.remove(&key)?;
        self.now.insert(key, had.clone());
        Some(had)
    }

    /// Room made for a document, before it is told.
    fn turn(&mut self) {
        if self.now.len() > KEPT {
            self.before = std::mem::take(&mut self.now);
        }
    }
}

fn known() -> &'static Mutex<Known> {
    static KNOWN: OnceLock<Mutex<Known>> = OnceLock::new();
    KNOWN.get_or_init(Default::default)
}

fn says(text: &str, tell: Tell) -> Arc<Says> {
    let key = {
        let mut h = DefaultHasher::new();
        (text, tell as usize).hash(&mut h);
        h.finish()
    };
    if let Some(had) = crate::held(known()).get(key) {
        return had;
    }
    let block = text.chars().filter(|c| check::is_block(*c) && c.is_alphabetic()).count();
    let mut end = text.len().min(ENOUGH);
    while !text.is_char_boundary(end) {
        end += 1;
    }
    let latin = check::latin_of(text, |_| 1);
    let words = latin.split_whitespace().filter(|w| w.chars().any(char::is_alphabetic)).count();
    let letters = latin.chars().filter(|c| c.is_alphabetic()).count();
    let (tag, sure) = match by_short_words(&text[..end]) {
        // A line of a few letters says nothing that is listened to.
        _ if letters + block * 3 < SOME_LETTERS => Default::default(),
        // So many of one language's and no other's need no asking, which costs a
        // long document seconds.
        Some((tag, sure)) if block == 0 && sure >= 1. => (tag, sure),
        _ => tell(&text[..end]).unwrap_or_default(),
    };
    let sides = if base(&tag) == "en" || sure < SURE { sides_of_english(text) } else { (0, 0) };
    let new = Arc::new(Says { tag, sure, letters: letters + block * 3, words, block, sides });
    crate::held(known()).now.insert(key, new.clone());
    new
}

fn base(tag: &str) -> String {
    tag.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase()
}

/// The regions that write English as Britain does.
const BRITISH: &[&str] = &["GB", "IE", "AU", "NZ", "ZA", "IN", "PK", "BD", "LK", "SG", "MY", "HK", "MT", "CY", "KE", "NG", "GH", "UG", "TZ", "ZW", "ZM", "BW", "JM", "TT", "BB", "GI", "IM", "JE", "GG"];

fn british(region: &str) -> bool {
    BRITISH.iter().any(|r| r.eq_ignore_ascii_case(region))
}

/// The region a tag names: `en-AU`, `zh_Hans_CN`.
fn region_of(tag: &str) -> Option<&str> {
    tag.split(['-', '_']).skip(1).find(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_alphabetic()))
}

impl Here {
    /// The variant of English the system is set to.
    pub fn english(&self) -> &'static str {
        let own = self.languages.iter().filter(|l| base(l) == "en").find_map(|l| region_of(l));
        if british(own.unwrap_or(&self.region)) { "en-GB" } else { "en-US" }
    }

    /// The first of its languages, as a document too short to tell is in.
    fn first(&self) -> Told {
        Told { found: false, ..self.told(self.languages.first().map_or("en", String::as_str), (0, 0)) }
    }

    /// A tag as the check has it, the words of each side of English counted.
    fn told(&self, tag: &str, (american, british): (u32, u32)) -> Told {
        let of = base(tag);
        if of == "en" {
            let key = match american.cmp(&british) {
                std::cmp::Ordering::Greater => "en-US",
                std::cmp::Ordering::Less => "en-GB",
                std::cmp::Ordering::Equal => self.english(),
            };
            return Told { tag: key.into(), check: Some(key), found: true };
        }
        let key = check::LANGUAGES.iter().map(|(key, _)| *key).find(|key| base(key) == of);
        Told { tag: key.map_or_else(|| tag.to_string(), str::to_string), check: key, found: true }
    }
}

/// What a document of these paragraphs is in, and the language each of them is
/// checked in: none for one in a language there is no check of. What is no prose
/// in them is blanked before.
pub fn tell(paragraphs: &[&str], here: &Here, tell: Tell) -> (Told, Vec<Option<&'static str>>) {
    crate::held(known()).turn();
    let all: Vec<Arc<Says>> = paragraphs.iter().map(|p| says(p, tell)).collect();
    let sides = all.iter().fold((0, 0), |n, s| (n.0 + s.sides.0, n.1 + s.sides.1));
    // The one most of its letters are in, by those that say.
    let most = |of: &dyn Fn(&Says) -> bool| {
        let mut by: Vec<(String, usize)> = Vec::new();
        for s in all.iter().filter(|s| s.letters >= SOME_LETTERS && s.sure >= SOME_SURE && of(s)) {
            match by.iter_mut().find(|(tag, _)| *tag == s.tag) {
                Some((_, n)) => *n += s.letters,
                None => by.push((s.tag.clone(), s.letters)),
            }
        }
        by.into_iter().max_by_key(|(_, n)| *n).map(|(tag, _)| tag)
    };
    // One of short lines, a list or a poem, is told by all of them together.
    let together = || {
        let mut text = String::new();
        for p in paragraphs.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
            text.push_str(p);
            text.push('\n');
            if text.len() > ENOUGH {
                break;
            }
        }
        let s = says(&text, tell);
        (s.letters >= SOME_LETTERS && s.sure >= SOME_SURE).then(|| s.tag.clone())
    };
    let found = most(&|_| true).or_else(together);
    let mut told = found.map_or_else(|| here.first(), |tag| here.told(&tag, sides));
    // The Latin words of a Chinese text are another language's: the one its Latin
    // paragraphs are in, else the first the person has a check for, else English.
    let latin = if matches!(base(&told.tag).as_str(), "zh" | "ja" | "ko" | "yue") {
        let tag = most(&|s| !s.is_block()).or_else(|| here.languages.iter().find(|l| here.told(l, sides).check.is_some()).cloned());
        here.told(tag.as_deref().unwrap_or("en"), sides).check
    } else {
        told.check
    };
    told.check = latin;
    let each = all
        .iter()
        .map(|s| match s.alone() && !s.is_block() {
            true => here.told(&s.tag, sides).check,
            false => latin,
        })
        .collect();
    (told, each)
}

/// The same of one paragraph on its own, of a document that says of its other
/// words what they are in.
pub fn tell_one(text: &str, here: &Here, by: Tell) -> Option<&'static str> {
    tell(&[text], here, by).1.first().copied().flatten()
}

/// The telling there is without a system's: by the short words that make up a
/// third of any text in each language, which the others lack.
pub fn by_short_words(text: &str) -> Option<(String, f32)> {
    const SHORT: [(&str, &[&str]); 5] = [
        ("en", &["the", "of", "and", "to", "in", "is", "that", "it", "was", "for", "with", "as", "are", "this", "be", "on", "at", "by", "from", "not", "have", "has", "you", "we", "they", "which", "or", "an", "his", "her", "will", "can", "their", "were", "been", "there", "if", "when", "what", "so"]),
        ("fr", &["le", "la", "les", "des", "et", "est", "une", "un", "du", "dans", "que", "qui", "pour", "pas", "sur", "au", "avec", "ce", "il", "elle", "sont", "ne", "plus", "par", "je", "vous", "nous", "mais", "ou", "cette", "ses", "aux", "être", "à", "été", "ils"]),
        ("de", &["der", "die", "das", "und", "ist", "ein", "eine", "nicht", "mit", "den", "von", "zu", "auf", "im", "für", "dem", "sich", "es", "ich", "auch", "als", "wie", "werden", "sind", "wir", "sie", "bei", "aus", "nach", "oder", "einen", "wird", "war", "dass", "einer", "am"]),
        ("es", &["el", "los", "las", "que", "y", "en", "un", "una", "es", "por", "con", "para", "del", "se", "su", "al", "lo", "como", "más", "pero", "sus", "está", "son", "fue", "no", "le", "ya", "muy", "hay", "este", "esta", "entre", "cuando", "también", "porque", "todo"]),
        ("", &["il", "di", "che", "della", "sono", "não", "uma", "os", "het", "een", "van", "och", "att", "det", "og", "ikke", "się", "nie", "jest"]),
    ];
    let words: Vec<String> = check::latin_of(text, |_| 1).split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    if words.is_empty() {
        let block = text.chars().find(|c| check::is_block(*c) && c.is_alphabetic())?;
        let tag = match block as u32 {
            0x3040..=0x30FF => "ja",
            0xAC00..=0xD7FF | 0x1100..=0x11FF => "ko",
            _ => "zh",
        };
        return Some((tag.into(), 1.));
    }
    let mut hits: Vec<(&str, usize)> = SHORT.iter().map(|(tag, short)| (*tag, words.iter().filter(|w| short.contains(&w.as_str())).count())).collect();
    hits.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let ((tag, first), (_, second)) = (hits[0], hits[1]);
    if first == 0 || first == second || tag.is_empty() {
        return None;
    }
    // Six of them and no other's is as sure as this gets.
    Some((tag.into(), ((first - second) as f32 / first as f32 * (0.4 + 0.1 * first as f32)).min(1.)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGLISH: &str = "It was late and the rain had not stopped, so we stayed in the house and read what was left of the paper.";
    const FRENCH: &str = "Il était tard et la pluie ne cessait pas, alors nous sommes restés dans la maison pour lire le journal.";
    const GERMAN: &str = "Es war spät und der Regen hörte nicht auf, also blieben wir im Haus und lasen die Zeitung, die noch auf dem Tisch lag.";

    fn mac(languages: &[&str], region: &str) -> Here {
        Here { languages: languages.iter().map(|l| l.to_string()).collect(), region: region.into() }
    }

    fn of(paragraphs: &[&str], here: &Here) -> (String, Vec<Option<&'static str>>) {
        let (told, each) = tell(paragraphs, here, by_short_words);
        (told.tag, each)
    }

    #[test]
    fn each_paragraph_is_in_its_own_language() {
        let here = mac(&["en-US"], "US");
        assert_eq!(of(&[ENGLISH, "Titre", FRENCH, ENGLISH, GERMAN], &here), ("en-US".into(), vec![Some("en-US"), Some("en-US"), Some("fr"), Some("en-US"), Some("de")]));
        // A short one is in the document's.
        assert_eq!(of(&["Le titre", FRENCH, "Fin"], &here), ("fr".into(), vec![Some("fr"); 3]));
    }

    #[test]
    fn one_too_short_to_tell_is_in_the_systems() {
        assert_eq!(of(&["Hm"], &mac(&["de-DE", "en-US"], "DE")).0, "de");
        assert_eq!(of(&[""], &mac(&["en-AU"], "AU")).0, "en-GB");
        assert_eq!(of(&["Hm"], &mac(&["pl-PL"], "PL")), ("pl-PL".into(), vec![None]));
    }

    #[test]
    fn the_words_say_which_english_it_is() {
        let american = mac(&["en-US"], "US");
        let both = "The colour of the centre is not the color of the edge, and the flavour of it is honoured by all of them.";
        assert_eq!(of(&[both], &american).0, "en-GB");
        assert_eq!(of(&["The color of the center is not what the theater has in the program that it was given to."], &mac(&["en-GB"], "GB")).0, "en-US");
        // The whole document goes by it, a paragraph that says nothing with it.
        assert_eq!(of(&[ENGLISH, both], &american).1, vec![Some("en-GB"); 2]);
    }

    #[test]
    fn a_text_that_says_nothing_of_it_is_in_the_systems_english() {
        for (here, key) in [(mac(&["en-US"], "US"), "en-US"), (mac(&["en-AU"], "AU"), "en-GB"), (mac(&["zh-Hans-AU", "en-AU"], "AU"), "en-GB"), (mac(&["zh-Hans-CN", "en-US"], "AU"), "en-US"), (mac(&["fr-FR"], "GB"), "en-GB"), (mac(&["zh-Hans-CN"], "CN"), "en-US"), (mac(&["en"], "NZ"), "en-GB")] {
            assert_eq!(of(&[ENGLISH], &here).0, key, "{here:?}");
        }
    }

    #[test]
    fn the_latin_words_of_a_chinese_text_are_still_checked() {
        let here = mac(&["zh-Hans-AU", "en-AU"], "AU");
        assert_eq!(of(&["今天的天气很好，我们去公园散步。", "这个 model 的 output 不对，要再看一遍。"], &here), ("zh".into(), vec![Some("en-GB"); 2]));
    }

    /// A document of more paragraphs than are kept is told once, and a pause in it
    /// asks for what is new alone.
    #[test]
    fn a_long_document_is_told_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        fn counts(_: &str) -> Option<(String, f32)> {
            ASKED.fetch_add(1, Ordering::Relaxed);
            Some(("nl".into(), 0.95))
        }
        let here = mac(&["en-US"], "US");
        let all: Vec<String> = (0..KEPT + 5_000).map(|n| format!("Zin nummer {n} staat hier met wat woorden erbij")).collect();
        let told = |all: &[String]| tell(&all.iter().map(String::as_str).collect::<Vec<_>>(), &here, counts).0.tag;
        assert_eq!(told(&all), "nl");
        let once = ASKED.load(Ordering::Relaxed);
        for n in 0..3 {
            let mut now = all.clone();
            now[7] = format!("Een andere zin die {n} keer is geschreven");
            told(&now);
        }
        assert!((KEPT..=all.len()).contains(&once) && ASKED.load(Ordering::Relaxed) <= once + 3, "{once} {}", ASKED.load(Ordering::Relaxed));
    }

    #[test]
    fn a_language_with_no_check_is_named_and_let_be() {
        fn italian(_: &str) -> Option<(String, f32)> {
            Some(("it".into(), 0.99))
        }
        let (told, each) = tell(&["Era tardi e la pioggia non smetteva, così siamo rimasti in casa a leggere il giornale."], &mac(&["en-US"], "US"), italian);
        assert_eq!((told.tag.as_str(), told.check, each), ("it", None, vec![None]));
    }

    #[test]
    fn a_choice_nobody_made_is_automatic() {
        assert_eq!((check::choice_before("en-US"), check::choice_before("fr"), check::choice_before("xx"), check::choice("en-US")), ("auto", "fr", "auto", "en-US"));
    }
}
