//! Word-processor font resolution: map a requested family + bold/italic to an available face,
//! with metric-compatible substitutes for common proprietary document fonts, and Word-style line
//! metrics (Windows ascent/descent, which is what Word uses for single line spacing).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use skrifa::raw::TableProvider;

use crate::missing::{self, By, Here};
use crate::{FaceRef, FontDb};

/// A requested font resolved to a face.
#[derive(Clone, Copy, Debug)]
pub struct Resolved {
    pub face: FaceRef,
    /// The face isn't bold but bold was asked for: embolden when drawing.
    pub synth_bold: bool,
    /// The face isn't italic but italic was asked for: slant when drawing.
    pub synth_italic: bool,
    /// The requested family wasn't available.
    pub substituted: bool,
}

/// Open faces drawn to the widths and the line of one of Office's, letter by letter (Open Metric Fonts, OFL), so a line and a page break where they do in Office. They are used where they have been added. (Studio addition.)
pub const STAND_INS: [(&str, &str); 41] = [
    ("Aptos", "Morrow Sans"),
    ("Aptos Light", "Morrow Sans Light"),
    ("Aptos SemiBold", "Morrow Sans SemiBold"),
    ("Aptos Display", "Morrow Sans Display"),
    ("Aptos Narrow", "Morrow Sans Narrow"),
    ("Aptos Serif", "Morrow Serif"),
    ("Aptos Mono", "Morrow Mono"),
    ("Segoe UI", "Casement"),
    ("Segoe UI Light", "Casement Light"),
    ("Segoe UI Semibold", "Casement Semibold"),
    ("Calibri Light", "Vernier Light"),
    ("Candara", "Taper"),
    ("Candara Light", "Taper Light"),
    ("Corbel", "Lintel"),
    ("Corbel Light", "Lintel Light"),
    ("Constantia", "Fidela"),
    ("Consolas", "Balm Mono"),
    ("Garamond", "Colines"),
    ("Century Gothic", "Compass"),
    ("Book Antiqua", "Vellum"),
    ("Palatino Linotype", "Loggia"),
    ("Bookman Old Style", "Bindery"),
    ("Century Schoolbook", "Hornbook"),
    ("Century", "Almanac"),
    ("Goudy Old Style", "Oakwood"),
    ("Perpetua", "Ditchling"),
    ("Calisto MT", "Ursa"),
    ("Gill Sans MT", "Rill"),
    ("Gill Sans MT Condensed", "Rill Condensed"),
    ("Gill Sans MT Ext Condensed Bold", "Rill Ext Condensed Bold"),
    ("Gill Sans Ultra Bold", "Rill Ultra Bold"),
    ("Gill Sans Ultra Bold Condensed", "Rill Ultra Bold Condensed"),
    ("Franklin Gothic Book", "Leyden Book"),
    ("Franklin Gothic Medium", "Leyden Medium"),
    ("Franklin Gothic Medium Cond", "Leyden Medium Cond"),
    ("Franklin Gothic Demi", "Leyden Demi"),
    ("Franklin Gothic Demi Cond", "Leyden Demi Cond"),
    ("Franklin Gothic Heavy", "Leyden Heavy"),
    ("Tw Cen MT", "Zenith"),
    ("Tw Cen MT Condensed", "Zenith Condensed"),
    ("Tw Cen MT Condensed Extra Bold", "Zenith Condensed Extra Bold"),
];

/// The open face drawn to the widths of this one of Office's. (Studio addition.)
pub fn stand_in(family: &str) -> Option<&'static str> {
    let family = family.trim();
    STAND_INS.iter().find(|(theirs, _)| theirs.eq_ignore_ascii_case(family)).map(|(_, ours)| *ours)
}

/// An East Asian face of Office's or of Windows', the faces of other systems of its kind, and how tall its line is in ems. (Studio addition.)
struct EastAsian {
    names: &'static [&'static str],
    near: &'static [&'static str],
    line: f64,
}

const EAST_ASIAN: [EastAsian; 15] = [
    EastAsian { names: &["simsun", "宋体", "nsimsun", "新宋体"], near: &["Songti SC", "STSong", "Noto Serif CJK SC", "Source Han Serif SC", "Noto Serif SC"], line: 1.3 },
    EastAsian { names: &["simhei", "黑体"], near: &["Heiti SC", "STHeiti", "Noto Sans CJK SC", "Source Han Sans SC", "Noto Sans SC"], line: 1.3 },
    EastAsian { names: &["kaiti", "楷体", "楷体_gb2312", "kaiti_gb2312"], near: &["Kaiti SC", "STKaiti", "LXGW WenKai"], line: 1.3 },
    EastAsian { names: &["fangsong", "仿宋", "仿宋_gb2312", "fangsong_gb2312"], near: &["STFangsong", "Fangsong SC", "Songti SC"], line: 1.3 },
    EastAsian { names: &["microsoft yahei", "微软雅黑", "microsoft yahei ui"], near: &["PingFang SC", "Hiragino Sans GB", "Noto Sans CJK SC", "Source Han Sans SC", "Noto Sans SC"], line: 1.72 },
    EastAsian { names: &["dengxian", "等线"], near: &["PingFang SC", "Hiragino Sans GB", "Noto Sans CJK SC", "Source Han Sans SC", "Noto Sans SC"], line: 1.36 },
    EastAsian { names: &["microsoft jhenghei", "微軟正黑體"], near: &["PingFang TC", "Heiti TC", "Noto Sans CJK TC"], line: 1.73 },
    EastAsian { names: &["ms gothic", "ｍｓ ゴシック", "ms pgothic", "ｍｓ ｐゴシック"], near: &["Hiragino Sans", "Hiragino Kaku Gothic ProN", "Noto Sans CJK JP"], line: 1.3 },
    EastAsian { names: &["ms mincho", "ｍｓ 明朝", "ms pmincho", "ｍｓ ｐ明朝"], near: &["Hiragino Mincho ProN", "Noto Serif CJK JP"], line: 1.3 },
    EastAsian { names: &["meiryo", "メイリオ"], near: &["Hiragino Sans", "Hiragino Kaku Gothic ProN", "Noto Sans CJK JP"], line: 1.95 },
    EastAsian { names: &["yu gothic", "游ゴシック", "yu gothic light", "游ゴシック light", "yu gothic medium", "游ゴシック medium"], near: &["YuGothic", "Hiragino Sans", "Hiragino Kaku Gothic ProN", "Noto Sans CJK JP"], line: 1.43 },
    EastAsian { names: &["yu mincho", "游明朝", "yu mincho light", "游明朝 light", "yu mincho demibold", "游明朝 demibold"], near: &["YuMincho", "Hiragino Mincho ProN", "Noto Serif CJK JP"], line: 1.43 },
    EastAsian { names: &["malgun gothic", "맑은 고딕"], near: &["Apple SD Gothic Neo", "Noto Sans CJK KR"], line: 1.73 },
    EastAsian { names: &["batang", "바탕", "batangche", "바탕체"], near: &["AppleMyungjo", "Noto Serif CJK KR", "Apple SD Gothic Neo"], line: 1.3 },
    EastAsian { names: &["pmingliu", "新細明體", "mingliu", "細明體"], near: &["Songti TC", "LiSong Pro", "Noto Serif CJK TC", "PingFang TC"], line: 1.3 },
];

fn east_asian(family: &str) -> Option<&'static EastAsian> {
    let family = family.trim().to_lowercase();
    EAST_ASIAN.iter().find(|f| f.names.contains(&family.as_str()))
}

/// The open faces and those of other systems that stand in for one of Office's, or of the systems', the nearest first. None for a name that is no such face's. (Studio addition.)
pub fn near(family: &str) -> impl Iterator<Item = &'static str> + use<> {
    stand_in(family).into_iter().chain(east_asian(family).into_iter().flat_map(|f| f.near.iter().copied())).chain(substitutes(family).iter().copied())
}

/// Whether a family of Office's or of Windows' is one for Chinese, Japanese or Korean, by its name. (Studio addition.)
pub fn is_east_asian_name(family: &str) -> bool {
    east_asian(family).is_some()
}

/// Whether a family is here, or is one of Office's or of the systems' that others stand in for: Office has those wherever it is. (Studio addition.)
fn known_or_here(db: &FontDb, family: &str) -> bool {
    db.has_family(family) || near(family).next().is_some()
}

/// The face Word takes for one that is not here, by what the files opened said of it, where the name is not one of Office's that has its own to stand in for it. (Studio addition.)
pub fn in_place(family: &str) -> Option<String> {
    let db = FontDb::global();
    let said = missing::said(By::Word, family);
    let eastern = |f: &str| east_asian(f).is_some() || db.has_family(f) && db.face(f, "Regular").is_east_asian();
    let has = |f: &str| known_or_here(db, f);
    let on = Here { has: &has, eastern: &eastern };
    if family.trim().is_empty() || stand_in(family).is_some_and(|open| db.has_family(open)) {
        return None;
    }
    match near(family).next() {
        Some(_) => missing::other_name(said.as_ref(), &on),
        None => Some(missing::in_place(By::Word, family, said.as_ref(), false, &on)),
    }
}

/// How tall Word makes a line of an East Asian face, in ems, for one that stands in for it: measured on Word's own pages, by ElyOffice's makers and by the studio's. Those of Meiryo, Yu Gothic, Yu Mincho and MS Mincho are figures others have published (file-view's `docs/word.md`, Faces). (Studio addition.)
pub fn east_asian_line(family: &str) -> Option<f64> {
    // One no table knows is as tall as what Word takes for it, where that is not here itself.
    east_asian(family).or_else(|| in_place(family).filter(|f| !FontDb::global().has_family(f)).and_then(|f| east_asian(&f))).map(|f| f.line)
}

/// The face Word lends a letter of East Asia where the one named for it is Latin. (Studio addition.)
pub fn lent(hangul: bool, bold: bool, italic: bool) -> Option<Resolved> {
    missing::lent(hangul).map(|f| resolve(f, bold, italic)).filter(|r| r.face.is_east_asian())
}

const SANS: &[&str] = &["Carlito", "Helvetica Neue", "Arial", "Liberation Sans", "Noto Sans", "DejaVu Sans", "Source Sans 3"];

/// The sans faces of Office and Windows that have no open face of their own here. (Studio addition.)
const SANS_FACES: [&str; 22] = ["impact", "arial black", "calibri", "calibri light", "carlito", "aptos", "aptos display", "aptos narrow", "aptos light", "aptos semibold", "candara", "corbel", "segoe ui", "segoe ui light", "segoe ui semibold", "verdana", "tahoma", "trebuchet ms", "century gothic", "franklin gothic book", "franklin gothic medium", "gill sans mt"];

/// Substitutes to try, in order, for a family that isn't installed. None for one this list does not know, which goes by `missing`. (Studio change.)
/// Open fonts that are
/// metric-compatible come first (Carlito ↔ Calibri, Caladea ↔ Cambria, Liberation ↔ Arial /
/// Times New Roman / Courier New), then common system fonts, then our bundled families.
fn substitutes(family: &str) -> &'static [&'static str] {
    const SERIF: &[&str] = &["Caladea", "Times New Roman", "Liberation Serif", "Georgia", "Noto Serif", "DejaVu Serif", "Source Serif 4"];
    const MONO: &[&str] = &["Courier New", "Liberation Mono", "Menlo", "Consolas", "DejaVu Sans Mono", "JetBrains Mono"];
    const ARIAL: &[&str] = &["Liberation Sans", "Helvetica", "Helvetica Neue", "Arimo", "Source Sans 3"];
    const TIMES: &[&str] = &["Liberation Serif", "Times", "Tinos", "Source Serif 4"];
    const SYMBOL: &[&str] = &["Apple Symbols", "Segoe UI Symbol", "DejaVu Sans", "Noto Sans Symbols", "Source Sans 3"];
    // Persian / Arabic document fonts. Naskh (book) faces such as B Nazanin, B Lotus, B Zar and
    // Traditional Arabic, then the sans faces (B Yekan, B Titr, IRANSans) people use for
    // headings and screens. Open fonts with full Persian coverage first.
    const NASKH: &[&str] = &["Noto Naskh Arabic", "XB Zar", "XB Niloofar", "Amiri", "Vazirmatn", "Noto Sans Arabic", "DejaVu Sans", "Source Serif 4"];
    const ARABIC_SANS: &[&str] = &["Vazirmatn", "Sahel", "Shabnam", "Samim", "Noto Sans Arabic", "Noto Naskh Arabic", "DejaVu Sans", "Source Sans 3"];
    // Palatino Linotype / Book Antiqua: macOS ships the same design as "Palatino"; open
    // look-alikes with matching metrics (TeX Gyre Pagella, URW P052 / Palladio) on Linux.
    const PALATINO: &[&str] = &[
        "Palatino Linotype",
        "Palatino",
        "Book Antiqua",
        "TeX Gyre Pagella",
        "P052",
        "URW Palladio L",
        "Palladio",
        "Caladea",
        "Times New Roman",
        "Liberation Serif",
        "Georgia",
        "Noto Serif",
        "DejaVu Serif",
        "Source Serif 4",
    ];
    let f = family.to_ascii_lowercase();
    if is_persian_naskh(&f) {
        return NASKH;
    }
    if is_persian_sans(&f) {
        return ARABIC_SANS;
    }
    match f.as_str() {
        "palatino linotype" | "book antiqua" | "palatino" => PALATINO,
        "arial" | "helvetica" | "arial nova" => ARIAL,
        "times new roman" | "times" => TIMES,
        "courier new" | "courier" | "consolas" | "lucida console" => MONO,
        "symbol" | "wingdings" | "segoe ui symbol" | "webdings" => SYMBOL,
        "cambria"
        | "cambria math"
        | "georgia"
        | "garamond"
        | "constantia"
        | "baskerville old face"
        | "century"
        | "century schoolbook"
        | "bookman old style"
        | "sitka text"
        | "sitka"
        | "aptos serif" => SERIF,
        "aptos mono" => MONO,
        _ if SANS_FACES.contains(&f.as_str()) => SANS,
        _ => &[],
    }
}

/// Naskh-style Persian/Arabic document fonts (the "B …" family names come from the common
/// Persian font packs; matched by name only).
fn is_persian_naskh(f: &str) -> bool {
    const NAMES: &[&str] = &[
        "b nazanin",
        "b lotus",
        "b zar",
        "b mitra",
        "b badr",
        "b yagut",
        "b roya",
        "b compset",
        "b nazanin bold",
        "b lotus bold",
        "nazanin",
        "lotus",
        "zar",
        "mitra",
        "badr",
        "yagut",
        "roya",
        "ir nazanin",
        "ir lotus",
        "ir zar",
        "ir mitra",
        "ir badr",
        "irnazanin",
        "irlotus",
        "irzar",
        "irmitra",
        "irbadr",
        "traditional arabic",
        "simplified arabic",
        "arabic typesetting",
        "sakkal majalla",
        "adobe arabic",
        "andalus",
        "times new roman (arabic)",
    ];
    NAMES.contains(&f)
}

/// Sans Persian/Arabic fonts for headings and screens.
fn is_persian_sans(f: &str) -> bool {
    const NAMES: &[&str] = &[
        "b yekan",
        "b titr",
        "b homa",
        "b koodak",
        "b traffic",
        "b jadid",
        "b elham",
        "b kamran",
        "b davat",
        "b ferdosi",
        "yekan",
        "titr",
        "homa",
        "koodak",
        "traffic",
        "ir titr",
        "ir homa",
        "irtitr",
        "irhoma",
        "iransans",
        "iransansweb",
        "iran sans",
        "iranyekan",
        "iran yekan",
        "iranyekanweb",
        "dana",
        "estedad",
        "dubai",
        "aldhabi",
        "urdu typesetting",
        "arabic transparent",
    ];
    NAMES.contains(&f) || f.starts_with("iransans") || f.starts_with("iranyekan")
}

fn style_name(bold: bool, italic: bool) -> &'static str {
    match (bold, italic) {
        (false, false) => "Regular",
        (true, false) => "Bold",
        (false, true) => "Italic",
        (true, true) => "Bold Italic",
    }
}

/// Resolve `family` with bold/italic to a face (memoised until user fonts are added or removed,
/// [`FontDb::generation`]).
pub fn resolve(family: &str, bold: bool, italic: bool) -> Resolved {
    // By the faces there are and what files have said of them. (Studio change.)
    type Memo = ((u64, u64), HashMap<(String, bool, bool), Resolved>);
    static CACHE: OnceLock<Mutex<Memo>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(((0, 0), HashMap::new())));
    let db = FontDb::global();
    let generation = (db.generation(), missing::told());
    let key = (family.to_string(), bold, italic);
    {
        let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
        if c.0 != generation {
            *c = (generation, HashMap::new());
        }
        if let Some(r) = c.1.get(&key) {
            return *r;
        }
    }
    let (fam, substituted) = if db.has_family(family) {
        (family.to_string(), false)
    } else {
        // (Studio change: what Word takes for it, by what the file says; then one of the same kind.)
        let first = |name: &str| db.has_family(name).then(|| name.to_string()).or_else(|| near(name).find(|s| db.has_family(s)).map(String::from));
        let put = in_place(family).and_then(|f| first(&f)).or_else(|| first(family));
        (put.or_else(|| SANS.iter().find(|s| db.has_family(s)).map(|s| s.to_string())).unwrap_or_else(|| crate::FALLBACK_FAMILY.into()), true)
    };
    let face = db.face(&fam, style_name(bold, italic));
    let r = Resolved { synth_bold: bold && face.weight < 600.0, synth_italic: italic && !face.italic, substituted, face: FaceRef::of(&face) };
    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
    if c.0 == generation {
        c.1.insert(key, r);
    }
    r
}

/// The standard Unicode character for a Symbol or Wingdings character stored the way Word stores
/// it, as the private-use code U+F000 + the font's own code (U+F0B7 is the Symbol bullet). Used
/// when that font isn't installed: a substitute draws something else, or nothing, at the
/// private-use code. `None` for other fonts and for codes not in the table.
pub fn symbol_font_char(family: &str, c: char) -> Option<char> {
    let code = u32::from(c).checked_sub(0xF000)?;
    let u = match (family.to_ascii_lowercase().as_str(), code) {
        // Adobe Symbol encoding.
        ("symbol", 0xA7) => '\u{2663}',
        ("symbol", 0xA8) => '\u{2666}',
        ("symbol", 0xA9) => '\u{2665}',
        ("symbol", 0xAA) => '\u{2660}',
        ("symbol", 0xAE) => '\u{2192}',
        ("symbol", 0xB7) => '\u{2022}',
        ("symbol", 0xD7) => '\u{22C5}',
        ("symbol", 0xE0) => '\u{25CA}',
        // Wingdings characters common as list bullets.
        ("wingdings", 0x6C) => '\u{25CF}',
        ("wingdings", 0x6E) => '\u{25A0}',
        ("wingdings", 0x76) => '\u{2756}',
        ("wingdings", 0xA7) => '\u{25AA}',
        ("wingdings", 0xD8) => '\u{27A2}',
        ("wingdings", 0xFC) => '\u{2714}',
        _ => return None,
    };
    Some(u)
}

/// A line's (ascent, descent) from hhea values, both positive: the line gap goes above the ascent.
fn hhea_line(ascender: i16, descender: i16, line_gap: i16) -> (f64, f64) {
    (f64::from(ascender) + f64::from(line_gap.max(0)), f64::from(descender).abs())
}

/// Line metrics for a face in font units: (ascent, descent), both positive, the way word
/// processors measure single line spacing: the hhea values with the line gap above the ascent
/// (Word puts the first baseline that far below the line top), falling back to OS/2
/// usWinAscent/usWinDescent.
pub fn line_metrics(face: &crate::FontFace) -> (f64, f64) {
    static CACHE: OnceLock<Mutex<HashMap<u32, (f64, f64)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(v) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&face.id()) {
        return *v;
    }
    let mut v = (face.ascent.max(1.0), face.descent.abs());
    if let Some(f) = face.skrifa() {
        // hhea ascender + descender + line gap (Word on macOS), the gap above the ascent; OS/2
        // win metrics only when the hhea values are missing, and never more than twice the em.
        let hhea = f.hhea().ok().map(|h| hhea_line(h.ascender().to_i16(), h.descender().to_i16(), h.line_gap().to_i16()));
        let win = f.os2().ok().map(|o| (o.us_win_ascent() as f64, o.us_win_descent() as f64));
        let ok = |m: &(f64, f64)| m.0 > 0.0 && m.0 + m.1 <= face.upem * 2.0;
        if let Some(m) = hhea.filter(ok) {
            v = m;
        } else if let Some(m) = win.filter(ok) {
            v = m;
        }
    }
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(face.id(), v);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_gap_goes_above_the_ascent() {
        // Times New Roman (hhea 1825 / -443, gap 87), and a font with a large gap: Word puts the
        // first baseline the ascent plus the whole gap below the line top.
        assert_eq!(hhea_line(1825, -443, 87), (1912.0, 443.0));
        assert_eq!(hhea_line(1536, -512, 452), (1988.0, 512.0));
        // A negative gap adds nothing; the most negative descender doesn't overflow.
        assert_eq!(hhea_line(1000, -300, -50), (1000.0, 300.0));
        assert_eq!(hhea_line(1000, i16::MIN, 0), (1000.0, 32768.0));
    }

    /// (Studio addition.)
    #[test]
    fn an_east_asian_face_has_its_own_line_and_its_kind() {
        for (name, line) in [("Meiryo", 1.95), ("游ゴシック Light", 1.43), ("Yu Mincho", 1.43), ("MS Mincho", 1.3), ("宋体", 1.3), ("微软雅黑", 1.72)] {
            assert_eq!(east_asian_line(name), Some(line), "{name}");
        }
        assert_eq!(east_asian_line("Hiragino Sans"), None);
        let mut names: Vec<&str> = EAST_ASIAN.iter().flat_map(|f| f.names.iter().copied()).collect();
        assert!(names.iter().all(|n| n.to_lowercase() == *n), "looked for in small letters");
        let many = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), many, "each once");
    }

    #[test]
    fn unknown_family_substitutes() {
        let r = resolve("Definitely Not A Font 123", false, false);
        assert!(r.substituted);
        let b = resolve("Source Serif 4", true, false);
        assert!(!b.substituted);
        assert!(!b.synth_bold);
        let (a, d) = line_metrics(&b.face);
        assert!(a > 0.0 && d >= 0.0);
    }

    #[test]
    fn palatino_family_prefers_palatino_look_alikes_over_generic_serif() {
        for name in ["Palatino Linotype", "Book Antiqua", "palatino"] {
            let list = substitutes(name);
            let pos = |n: &str| list.iter().position(|x| *x == n);
            assert!(pos("Palatino").is_some() && pos("TeX Gyre Pagella").is_some() && pos("P052").is_some(), "{name}");
            // All of them come before the generic serif fallbacks (Caladea, Times New Roman).
            assert!(pos("Palatino") < pos("Caladea") && pos("TeX Gyre Pagella") < pos("Times New Roman"), "{name}");
        }
        // Other serif families are unchanged.
        assert_eq!(substitutes("Georgia").first(), Some(&"Caladea"));
    }

    #[test]
    fn symbol_font_chars_map_to_unicode() {
        assert_eq!(symbol_font_char("Symbol", '\u{F0B7}'), Some('\u{2022}'));
        assert_eq!(symbol_font_char("symbol", '\u{F0B7}'), Some('\u{2022}'));
        assert_eq!(symbol_font_char("Wingdings", '\u{F0A7}'), Some('\u{25AA}'));
        assert_eq!(symbol_font_char("Wingdings", '\u{F0D8}'), Some('\u{27A2}'));
        // Same code, other font; unknown codes; ordinary characters.
        assert_eq!(symbol_font_char("Arial", '\u{F0B7}'), None);
        assert_eq!(symbol_font_char("Symbol", '\u{F041}'), None);
        assert_eq!(symbol_font_char("Symbol", 'a'), None);
        assert_eq!(symbol_font_char("Symbol", '\u{10FFFF}'), None);
    }

    #[test]
    fn resolves_weights_named_as_their_own_family() {
        // Word stores a Medium face as the family "Inter Medium" (#219).
        let r = resolve("Inter Medium", false, false);
        assert!(!r.substituted && !r.synth_bold && !r.synth_italic);
        assert_eq!((r.face.family.as_str(), r.face.style.as_str()), ("Inter", "Medium"));
        // Bold and italic within it are drawn from the Medium face.
        let b = resolve("Inter Medium", true, true);
        assert_eq!(b.face.style, "Medium");
        assert!(!b.substituted && b.synth_bold && b.synth_italic);
    }

    #[test]
    fn synthesizes_missing_styles() {
        // JetBrains Mono ships only Regular here.
        let r = resolve("JetBrains Mono", true, true);
        assert!(r.synth_bold && r.synth_italic);
    }
}
