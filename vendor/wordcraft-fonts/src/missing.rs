//! What a face that is not here is set in: the face Office takes in its place, by what the file says of it. (Studio addition.)
//!
//! The rules are Word's, PowerPoint's and Excel's for the Mac as their PDFs show them (file-view's `docs/word.md`, Faces). They name faces of Office's own; `word::near` has the faces that stand in for one of those where Office is not here either.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

/// Whose rule it is. A file says of its faces to its own kind alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum By {
    Word,
    Deck,
    Sheet,
}

/// The kind of letters a file says a face has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Unsaid,
    Roman,
    Other,
}

/// What a file says of a face beside its name: `w:font` of Word's font table, `pitchFamily` and `charset` in a deck, `family` and `charset` of a workbook's font. What is said of its PANOSE number and its pitch is left out, since Office goes by neither.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    /// The other name Word is given, whole: a comma in it is a letter of the name.
    pub alt: Option<String>,
    pub kind: Kind,
    pub charset: Option<u8>,
}

pub const JAPANESE: u8 = 0x80;
pub const KOREAN: u8 = 0x81;
pub const SIMPLIFIED: u8 = 0x86;
pub const TRADITIONAL: u8 = 0x88;

fn of_east_asia(charset: u8) -> bool {
    matches!(charset, JAPANESE | KOREAN | SIMPLIFIED | TRADITIONAL)
}

/// The East Asian character set the product's language goes by, 0 for none.
static HOME: AtomicU8 = AtomicU8::new(0);

pub fn set_home(charset: u8) {
    if HOME.swap(charset, Ordering::AcqRel) != charset {
        TOLD.fetch_add(1, Ordering::AcqRel);
    }
}

fn home() -> u8 {
    match HOME.load(Ordering::Acquire) {
        0 => SIMPLIFIED,
        set => set,
    }
}

type Heard = HashMap<(By, String), Said>;
static HEARD: LazyLock<Mutex<Heard>> = LazyLock::new(Default::default);
/// Moves with everything said, for what is remembered by it.
static TOLD: AtomicU64 = AtomicU64::new(0);

pub fn told() -> u64 {
    TOLD.load(Ordering::Acquire)
}

/// Keeps what a file says of a face. The first file to name it is believed for as long as the product runs, as in Word, so an open document stays as it is when another comes. Whether it was news.
pub fn say(by: By, name: &str, said: Said) -> bool {
    let mut heard = HEARD.lock().unwrap_or_else(|e| e.into_inner());
    let key = (by, name.trim().to_lowercase());
    if key.1.is_empty() || heard.contains_key(&key) {
        return false;
    }
    heard.insert(key, said);
    TOLD.fetch_add(1, Ordering::AcqRel);
    true
}

pub fn said(by: By, name: &str) -> Option<Said> {
    HEARD.lock().unwrap_or_else(|e| e.into_inner()).get(&(by, name.trim().to_lowercase())).cloned()
}

/// Chinese, Japanese or Korean in a name.
fn eastern(name: &str) -> bool {
    name.chars().any(|c| matches!(c as u32, 0x2E80..=0x9FFF | 0xAC00..=0xD7FF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF))
}

fn hangul(name: &str) -> bool {
    name.chars().any(|c| matches!(c as u32, 0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7FF))
}

/// The face for a character set of East Asia.
fn by_charset(by: By, charset: u8, roman: bool) -> &'static str {
    match (by, charset, roman) {
        (By::Word, JAPANESE, _) | (By::Deck, JAPANESE, _) => "Yu Gothic",
        (By::Word, KOREAN, true) => "Batang",
        (_, KOREAN, _) => "Malgun Gothic",
        (By::Word, TRADITIONAL, true) | (By::Sheet, TRADITIONAL, _) => "PMingLiU",
        (_, TRADITIONAL, _) => "Microsoft JhengHei",
        (By::Sheet, JAPANESE, _) => "MS Mincho",
        (By::Word, _, true) | (By::Sheet, _, _) => "SimSun",
        _ => "Microsoft YaHei",
    }
}

/// The families Office knows by how their names begin, Word and PowerPoint alike.
fn by_beginning(name: &str) -> Option<&'static str> {
    const KNOWN: [(&str, &str); 20] = [
        ("ms sans serif", "Microsoft Sans Serif"),
        ("arial", "Arial"),
        ("helvetica", "Arial"),
        ("liberation sans", "Arial"),
        ("albany", "Arial"),
        ("times", "Times New Roman"),
        ("tms rmn", "Times New Roman"),
        ("cg times", "Times New Roman"),
        ("liberation serif", "Times New Roman"),
        ("thorndale", "Times New Roman"),
        ("courier", "Courier New"),
        ("segoe ui", "Segoe UI"),
        ("myriad pro", "Segoe UI"),
        ("open sans", "Segoe UI"),
        ("droid sans", "Segoe UI"),
        ("lucida grande", "Segoe UI"),
        ("dejavu sans", "Verdana"),
        ("palatino", "Palatino Linotype"),
        ("futura", "Century Gothic"),
        ("adobe garamond", "Garamond"),
    ];
    let name = name.to_lowercase();
    if name == "helv" {
        return Some("Arial");
    }
    if name.starts_with("brush script") {
        return Some("Brush Script MT");
    }
    KNOWN.iter().find(|(start, _)| name.starts_with(start)).map(|(_, face)| *face)
}

/// The family that is here of which this name is a weight or a style: the name less its last words, or the name itself where a hyphen stands for a space in it, as in a PostScript name.
fn less_its_last_words(name: &str, has: &dyn Fn(&str) -> bool) -> Option<String> {
    let spaced = name.trim().replace('-', " ");
    if spaced != name.trim() && has(&spaced) {
        return Some(spaced);
    }
    let mut rest = name.trim();
    while let Some((before, _)) = rest.rsplit_once(' ') {
        rest = before.trim_end();
        if has(rest) {
            return Some(rest.to_string());
        }
    }
    None
}

/// What this machine can answer of a family.
pub struct Here<'a> {
    /// Whether it is here, or is one of Office's own that something stands in for.
    pub has: &'a dyn Fn(&str) -> bool,
    /// Whether it is a face for Chinese, Japanese or Korean.
    pub eastern: &'a dyn Fn(&str) -> bool,
}

/// The other name a file gives a face, where that one is here. A Latin face is not taken for one that is said to be East Asian.
pub fn other_name(said: Option<&Said>, here: &Here) -> Option<String> {
    let said = said?;
    let alt = said.alt.as_deref()?.trim();
    ((here.has)(alt) && (!said.charset.is_some_and(of_east_asia) || (here.eastern)(alt))).then(|| alt.to_string())
}

/// The face Office takes for one that is not here. `east`: for East Asian letters, which a deck names a face of their own for.
pub fn in_place(by: By, name: &str, said: Option<&Said>, east: bool, here: &Here) -> String {
    let name = name.trim();
    let roman = said.is_some_and(|s| s.kind == Kind::Roman);
    let charset = said.and_then(|s| s.charset);
    let of = |charset: u8| by_charset(by, charset, roman).to_string();
    match by {
        By::Word => {
            if let Some(alt) = other_name(said, here) {
                return alt;
            }
            if let Some(charset) = charset.filter(|c| of_east_asia(*c)) {
                return of(charset);
            }
            if let Some(known) = by_beginning(name).filter(|_| !matches!(charset, Some(0x02 | 0xA3 | 0xB1 | 0xB2 | 0xDE))) {
                return known.into();
            }
            match (charset, roman) {
                (Some(0xDE), true) => "Angsana New",
                (Some(0xDE), false) => "Browallia New",
                (Some(0xB1 | 0xB2), true) => "Times New Roman",
                (Some(0x02 | 0xA3 | 0xB1 | 0xB2), _) => "Arial",
                (_, true) => "Cambria",
                // A face no file says anything of is a serif to Word, and one of East Asia by its name alone.
                _ if said.is_none() && eastern(name) => by_charset(by, home(), true),
                _ if said.is_none() => "Cambria",
                _ => "Calibri",
            }
            .into()
        }
        By::Deck => {
            if let Some(charset) = charset.filter(|c| of_east_asia(*c)) {
                // A weight that is not here of a family that is comes first.
                return less_its_last_words(name, here.has).filter(|f| (here.eastern)(f)).unwrap_or_else(|| of(charset));
            }
            if let Some(family) = less_its_last_words(name, here.has).filter(|f| (here.eastern)(f)) {
                return family;
            }
            if east {
                return of(home());
            }
            // Of two families it knows by their beginnings the Mac has its own.
            if let Some(family) = less_its_last_words(name, here.has).filter(|f| ["helvetica", "futura"].iter().any(|own| f.to_lowercase().starts_with(own))) {
                return family;
            }
            match (by_beginning(name), charset) {
                (Some(known), _) => known,
                (None, Some(0xB1 | 0xB2)) => "Arial",
                (None, _) if roman => "Cambria",
                _ => "Calibri",
            }
            .into()
        }
        By::Sheet => {
            if by_beginning(name) == Some("Times New Roman") {
                return "Times New Roman".into();
            }
            if let Some(family) = less_its_last_words(name, here.has) {
                return family;
            }
            // Excel goes by the character set of a font that says its family too.
            if let Some(charset) = charset.filter(|c| of_east_asia(*c) && said.is_some_and(|s| s.kind != Kind::Unsaid)) {
                return of(charset);
            }
            if hangul(name) {
                "Malgun Gothic".into()
            } else if eastern(name) {
                of(home())
            } else {
                "Times New Roman".into()
            }
        }
    }
}

/// What Word lends a letter of East Asia where the face named for it is a Latin one: Chinese and Japanese in SimSun, Korean in Batang. Word was asked in Chinese; in the other three languages the product's own order is kept.
pub fn lent(hangul: bool) -> Option<&'static str> {
    match (hangul, home()) {
        (true, _) => Some("Batang"),
        (false, SIMPLIFIED) => Some("SimSun"),
        _ => None,
    }
}

/// What Word's font table says of each of its faces.
pub fn table(xml: &str) -> Vec<(String, Said)> {
    let mut all = Vec::new();
    for font in xml.split("<w:font ").skip(1) {
        let font = font.split("</w:font>").next().unwrap_or(font);
        let (tag, inner) = font.split_once('>').unwrap_or((font, ""));
        let Some(name) = value(tag, "w:name") else { continue };
        // One that ends in its own tag says nothing more, and the text after it is another's.
        let inner = if tag.trim_end().ends_with('/') { "" } else { inner };
        let of = |what: &str| inner.split('<').find_map(|t| t.strip_prefix(what).filter(|t| t.starts_with([' ', '/']))).and_then(|t| value(t.split('>').next().unwrap_or(t), "w:val"));
        let said = Said {
            alt: of("w:altName").filter(|a| !a.trim().is_empty()),
            kind: match of("w:family").as_deref() {
                Some("roman") => Kind::Roman,
                Some("swiss" | "modern" | "script" | "decorative") => Kind::Other,
                _ => Kind::Unsaid,
            },
            charset: of("w:charset").and_then(|c| u8::from_str_radix(c.trim(), 16).ok()),
        };
        all.push((name, said));
    }
    all
}

/// What a tag says under a name, its marks as letters.
pub fn value(tag: &str, name: &str) -> Option<String> {
    let mut rest = tag;
    loop {
        let at = rest.find(name)?;
        let (before, after) = (rest.get(..at)?, rest.get(at + name.len()..)?);
        if (before.is_empty() || before.ends_with(char::is_whitespace))
            && let Some(quoted) = after.trim_start().strip_prefix('=').map(str::trim_start)
            && let Some(mark) = quoted.chars().next().filter(|c| matches!(c, '"' | '\''))
        {
            let said = quoted.get(1..)?.split(mark).next()?;
            return Some(said.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"));
        }
        rest = after;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: [&str; 7] = ["georgia", "kaiti", "tsangerjinkai02", "verdana", "futura", "times", "arial unicode ms"];

    fn put(by: By, name: &str, said: Option<Said>, east: bool) -> String {
        let has = |f: &str| HERE.contains(&f.to_lowercase().as_str());
        let eastern = |f: &str| ["kaiti", "tsangerjinkai02", "arial unicode ms"].contains(&f.to_lowercase().as_str());
        in_place(by, name, said.as_ref(), east, &Here { has: &has, eastern: &eastern })
    }

    /// A made font table, each face with one thing said of it, and what Word set it in.
    #[test]
    fn word_goes_by_the_other_name_then_the_character_set_then_the_family() {
        let cases = [
            ("", "Calibri"),
            (r#"<w:family w:val="roman"/>"#, "Cambria"),
            (r#"<w:family w:val="swiss"/>"#, "Calibri"),
            (r#"<w:family w:val="modern"/><w:pitch w:val="fixed"/>"#, "Calibri"),
            (r#"<w:family w:val="script"/>"#, "Calibri"),
            (r#"<w:family w:val="decorative"/>"#, "Calibri"),
            (r#"<w:family w:val="auto"/>"#, "Calibri"),
            (r#"<w:pitch w:val="fixed"/>"#, "Calibri"),
            (r#"<w:panose1 w:val="02020603050405020304"/><w:charset w:val="00"/><w:family w:val="auto"/>"#, "Calibri"),
            (r#"<w:panose1 w:val="02070309020205020404"/><w:charset w:val="00"/><w:family w:val="roman"/>"#, "Cambria"),
            (r#"<w:altName w:val="Georgia"/>"#, "Georgia"),
            (r#"<w:altName w:val="georgia"/><w:charset w:val="00"/><w:family w:val="swiss"/>"#, "georgia"),
            (r#"<w:altName w:val="Nowhere"/><w:family w:val="roman"/>"#, "Cambria"),
            (r#"<w:altName w:val="Nowhere,Georgia"/>"#, "Calibri"),
            (r#"<w:altName w:val="Georgia"/><w:charset w:val="86"/><w:family w:val="roman"/>"#, "SimSun"),
            (r#"<w:altName w:val="KaiTi"/><w:charset w:val="86"/><w:family w:val="roman"/>"#, "KaiTi"),
            (r#"<w:charset w:val="86"/><w:family w:val="roman"/>"#, "SimSun"),
            (r#"<w:charset w:val="86"/><w:family w:val="auto"/>"#, "Microsoft YaHei"),
            (r#"<w:charset w:val="80"/><w:family w:val="roman"/>"#, "Yu Gothic"),
            (r#"<w:charset w:val="81"/><w:family w:val="roman"/>"#, "Batang"),
            (r#"<w:charset w:val="81"/>"#, "Malgun Gothic"),
            (r#"<w:charset w:val="88"/><w:family w:val="roman"/>"#, "PMingLiU"),
            (r#"<w:charset w:val="88"/><w:family w:val="swiss"/>"#, "Microsoft JhengHei"),
            (r#"<w:charset w:val="CC"/><w:family w:val="roman"/>"#, "Cambria"),
            (r#"<w:charset w:val="B1"/><w:family w:val="swiss"/>"#, "Arial"),
            (r#"<w:charset w:val="B1"/><w:family w:val="roman"/>"#, "Times New Roman"),
        ];
        let xml: String = cases.iter().enumerate().map(|(i, (said, _))| format!("<w:font w:name=\"Made {i}\">{said}</w:font>")).collect();
        let table = table(&format!("<w:fonts>{xml}</w:fonts>"));
        assert_eq!(table.len(), cases.len());
        for ((name, said), (what, face)) in table.into_iter().zip(cases) {
            assert_eq!(put(By::Word, &name, Some(said), false), face, "{what}");
        }
    }

    #[test]
    fn word_knows_some_by_their_names() {
        let swiss = || Some(Said { kind: Kind::Other, ..Default::default() });
        for (name, face) in [("Arial Light", "Arial"), ("HelveticaNeueLT Std", "Arial"), ("Times LT Std", "Times New Roman"), ("Myriad Pro", "Segoe UI"), ("DejaVu Sans Mono", "Verdana"), ("Palatino LT Std", "Palatino Linotype"), ("Adobe Garamond Pro", "Garamond")] {
            assert_eq!(put(By::Word, name, None, false), face);
            assert_eq!(put(By::Word, name, swiss(), false), face);
        }
        // Said to be Chinese, or given another name, it is that.
        assert_eq!(put(By::Word, "Arial Any", Some(Said { charset: Some(SIMPLIFIED), ..Default::default() }), false), "Microsoft YaHei");
        assert_eq!(put(By::Word, "Arial Any", Some(Said { alt: Some("Georgia".into()), ..Default::default() }), false), "Georgia");
        // One no file says anything of.
        for (name, face) in [("Nowhere", "Cambria"), ("Nowhere Mono", "Cambria"), ("Verdana Foo", "Cambria"), ("思源黑体 CN", "SimSun"), ("TsangerJinKai02 W09", "Cambria")] {
            assert_eq!(put(By::Word, name, None, false), face);
        }
    }

    #[test]
    fn a_deck_goes_by_the_character_set_alone() {
        let set = |charset: u8, kind| Some(Said { charset: Some(charset), kind, ..Default::default() });
        for (name, said, east, face) in [
            ("Nowhere", None, false, "Calibri"),
            ("Nowhere", None, true, "Microsoft YaHei"),
            ("Nowhere", set(0, Kind::Other), false, "Calibri"),
            ("Nowhere", set(SIMPLIFIED, Kind::Roman), false, "Microsoft YaHei"),
            ("Nowhere", set(JAPANESE, Kind::Unsaid), true, "Yu Gothic"),
            ("Nowhere", set(KOREAN, Kind::Roman), true, "Malgun Gothic"),
            ("Nowhere", set(TRADITIONAL, Kind::Roman), true, "Microsoft JhengHei"),
            ("Times Bar", set(0, Kind::Other), false, "Times New Roman"),
            ("Verdana Foo", None, false, "Calibri"),
            ("Futura Std", None, false, "Futura"),
            ("Helvetica Std", None, false, "Arial"),
            ("TsangerJinKai02 W09", None, false, "TsangerJinKai02"),
            ("TsangerJinKai02 W09", set(SIMPLIFIED, Kind::Other), true, "TsangerJinKai02"),
        ] {
            assert_eq!(put(By::Deck, name, said, east), face, "{name}");
        }
    }

    #[test]
    fn a_workbook_takes_the_family_a_name_begins_with() {
        let set = |charset: u8, kind| Some(Said { charset: Some(charset), kind, ..Default::default() });
        for (name, said, face) in [
            ("Nowhere", None, "Times New Roman"),
            ("Nowhere", set(0, Kind::Other), "Times New Roman"),
            ("Nowhere", set(SIMPLIFIED, Kind::Unsaid), "Times New Roman"),
            ("Nowhere", set(SIMPLIFIED, Kind::Other), "SimSun"),
            ("Nowhere", set(JAPANESE, Kind::Roman), "MS Mincho"),
            ("Nowhere", set(KOREAN, Kind::Roman), "Malgun Gothic"),
            ("Nowhere", set(TRADITIONAL, Kind::Other), "PMingLiU"),
            ("Verdana Foo", None, "Verdana"),
            ("Futura Std", None, "Futura"),
            ("Times Foo", None, "Times New Roman"),
            ("TsangerJinKai02 W09", set(SIMPLIFIED, Kind::Roman), "TsangerJinKai02"),
            ("方正小标宋简体", None, "SimSun"),
            ("한글폰트", None, "Malgun Gothic"),
        ] {
            assert_eq!(put(By::Sheet, name, said, false), face, "{name}");
        }
    }

    #[test]
    fn a_table_is_read_as_it_is_written() {
        let xml = r#"<w:fonts><w:font w:name="A &amp; B"/><w:font w:name='C'><w:altName w:val=""/><w:charset w:characterSet="x" w:val="86"/></w:font><w:font w:name="D"><w:charset w:val="zz"/><w:family w:val="Roman?"/></w:font><w:font>"#;
        let table = table(xml);
        assert_eq!(table.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["A & B", "C", "D"]);
        assert_eq!(table[0].1, Said::default());
        assert_eq!(table[1].1, Said { charset: Some(0x86), ..Default::default() });
        assert_eq!(table[2].1, Said::default());
    }

    #[test]
    fn the_first_to_speak_of_a_face_is_believed() {
        let roman = Said { kind: Kind::Roman, ..Default::default() };
        let was = told();
        assert!(say(By::Word, " Heard Once ", roman.clone()) && told() > was);
        assert!(!say(By::Word, "heard once", Said::default()));
        assert_eq!(said(By::Word, "Heard Once"), Some(roman));
        assert_eq!(said(By::Deck, "Heard Once"), None);
    }
}
