//! The faces a document of Office names and this machine may lack. Word,
//! Excel and PowerPoint set nearly everything in Calibri or Cambria, which
//! come with Office and with no system. Carlito and Caladea are drawn to
//! their widths, letter for letter, so a line breaks and a column fits
//! where its author saw it do so. They are carried, and read in at the
//! first such document.
//!
//! Where Office is installed its own faces are used: a document's lines
//! then break where Office breaks them, and its letters are the same
//! ones. They stay where they are, inside Office, and are read from there
//! a family at a time, as a document names it. Aptos the person may have
//! from Microsoft without Office (`aptos.rs`), and it is read the same way.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use gpui::{font, App, SharedString, Window};

const FACES: [&[u8]; 8] = [
    include_bytes!("../assets/fonts/Carlito-Regular.ttf"),
    include_bytes!("../assets/fonts/Carlito-Bold.ttf"),
    include_bytes!("../assets/fonts/Carlito-Italic.ttf"),
    include_bytes!("../assets/fonts/Carlito-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/Caladea-Regular.ttf"),
    include_bytes!("../assets/fonts/Caladea-Bold.ttf"),
    include_bytes!("../assets/fonts/Caladea-Italic.ttf"),
    include_bytes!("../assets/fonts/Caladea-BoldItalic.ttf"),
];

/// Where a document names a Chinese or Japanese face that is not here, its
/// letters and its marks are set in the first face loaded that has them.
/// The one for the language the app is in is loaded first: another region's
/// has its marks in the middle of the line.
pub fn regional() -> &'static [&'static str] {
    match crate::i18n::lang() {
        "ja" => &["Hiragino Sans", "Yu Gothic", "Noto Sans CJK JP"],
        "zh-Hant" => &["PingFang TC", "Microsoft JhengHei", "Noto Sans CJK TC"],
        "ko" => &["Apple SD Gothic Neo", "Malgun Gothic", "Noto Sans CJK KR"],
        // PingFang is one file with every region in it, Hong Kong's first.
        _ => &["Hiragino Sans GB", "Microsoft YaHei", "Noto Sans CJK SC"],
    }
}

/// Whose text a face is read in for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum For {
    Word,
    Deck,
    /// A workbook's text is the window's own.
    Sheet,
}

/// The faces Office keeps for itself and those fetched from Microsoft, listed at the first asking and again once one was fetched. None where there is neither.
static OFFICES: Mutex<Option<Option<&'static wordcraft_fonts::FontDb>>> = Mutex::new(None);

fn offices() -> Option<&'static wordcraft_fonts::FontDb> {
    *OFFICES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(|| {
        let dirs: Vec<_> = crate::sys::office_fonts().into_iter().chain(file_core::aptos::folder()).collect();
        // Kept for the app's life, as the faces read from it are. A second is made at most once, when Aptos comes.
        (!dirs.is_empty()).then(|| &*Box::leak(Box::new(wordcraft_fonts::FontDb::with_font_dirs(dirs))))
    })
}

/// How many times faces came while the app ran: a pane laid out at another count lays its file out anew.
static ARRIVALS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn arrivals() -> usize {
    ARRIVALS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Aptos has come: its families are read in for the documents already open, which are laid out anew.
pub fn arrived(cx: &mut App) {
    let Some(folder) = file_core::aptos::folder() else { return };
    *OFFICES.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let names = wordcraft_fonts::FontDb::with_font_dirs(vec![folder]).families();
    BROUGHT.lock().unwrap_or_else(|e| e.into_inner()).retain(|(_, n)| !names.iter().any(|f| f.eq_ignore_ascii_case(n)));
    for to in [For::Word, For::Deck, For::Sheet] {
        bring(&names, to);
    }
    read_in(cx);
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).clear();
    ARRIVALS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    cx.refresh_windows();
}

/// The families Office has, for the lists of faces.
pub fn families() -> Vec<String> {
    offices().map(|db| db.families()).unwrap_or_default()
}

/// The face of a family for measuring with: this machine's, or Office's own. None where neither has it.
pub fn face(name: &str, bold: bool, italic: bool) -> Option<std::sync::Arc<wordcraft_fonts::FontFace>> {
    let style = match (bold, italic) {
        (false, false) => "Regular",
        (true, false) => "Bold",
        (false, true) => "Italic",
        (true, true) => "Bold Italic",
    };
    let own = wordcraft_fonts::FontDb::global();
    if own.has_family(name) {
        return Some(own.face(name, style));
    }
    offices().filter(|db| db.has_family(name)).map(|db| db.face(name, style))
}

/// Whether text in a family is code: its name says so, or its letters are all one width. A Chinese or Japanese face has letters of one width as well (SimSun, MS Gothic) and is set in words, so one with Chinese in it goes by its name alone.
pub fn monospaced(name: &str) -> bool {
    static ASKED: std::sync::LazyLock<Mutex<HashMap<String, bool>>> = std::sync::LazyLock::new(Default::default);
    let name = name.trim();
    *ASKED.lock().unwrap_or_else(|e| e.into_inner()).entry(name.to_lowercase()).or_insert_with_key(|key| {
        const NAMED: [&str; 24] = ["courier", "consolas", "menlo", "monaco", "lucida console", "lucida sans typewriter", "andale", "inconsolata", "iosevka", "hack", "pragmata", "operator mono", "source code", "fira code", "cascadia", "sf mono", "terminal", "fixedsys", "typewriter", "letter gothic", "ocr a", "cmtt", "lmmono", "nimbus mono"];
        if NAMED.iter().any(|n| key.starts_with(n)) || key.split([' ', '-', '_']).any(|w| matches!(w, "mono" | "monospace" | "monospaced" | "code" | "typewriter")) {
            return true;
        }
        let Some(face) = face(name, false, false) else { return false };
        let wide = |c: char| Some(face.glyph_for(c)).filter(|g| *g != 0).map(|g| face.advance(g));
        let one = wide('i').filter(|w| *w > 0.);
        one.is_some() && "mW.l0".chars().all(|c| wide(c) == one) && wide('中').is_none() && wide('あ').is_none()
    })
}

/// Faces to give to the window at the next `read_in`, which is on the main thread: the family's name and its files.
static WAITING: Mutex<Vec<(String, wordcraft_fonts::FontData)>> = Mutex::new(Vec::new());

/// The families asked for so far, and for whom.
static BROUGHT: Mutex<Vec<(For, String)>> = Mutex::new(Vec::new());

/// Reads in the families of these names that Office has and this machine lacks. Off the main thread at a document's opening.
pub fn bring<S: AsRef<str>>(names: impl IntoIterator<Item = S>, to: For) {
    let Some(office) = offices() else { return };
    for name in names {
        let name = name.as_ref().trim();
        let mut brought = BROUGHT.lock().unwrap_or_else(|e| e.into_inner());
        if name.is_empty() || brought.iter().any(|(t, n)| *t == to && n.eq_ignore_ascii_case(name)) {
            continue;
        }
        brought.push((to, name.to_string()));
        if to == For::Deck {
            for_a_deck(name, office);
            continue;
        }
        let own = wordcraft_fonts::FontDb::global();
        // What the machine has of it, read in now: a family with one face loaded is never looked for further.
        let has: Vec<String> = if own.has_family(name) {
            own.face(name, "Regular");
            own.styles(name)
        } else {
            Vec::new()
        };
        if !office.has_family(name) || (to == For::Sheet && !has.is_empty()) {
            continue;
        }
        let mut files: Vec<wordcraft_fonts::FontData> = Vec::new();
        for style in office.styles(name).into_iter().filter(|s| !has.iter().any(|h| h.eq_ignore_ascii_case(s))) {
            let face = office.face(name, &style);
            // One file may hold several of the styles.
            if !files.iter().any(|f| std::ptr::eq((**f).as_ref(), face.data())) {
                files.push(face.shared());
            }
        }
        match to {
            For::Sheet => WAITING.lock().unwrap_or_else(|e| e.into_inner()).extend(files.into_iter().map(|file| (name.to_string(), file))),
            _ => drop(own.add_shared(files)),
        }
    }
}

/// A family for the slides. DeckCraft knows a family by one name, the newest its file gives in English; a deck may as well say 微软雅黑, or Calibri Light, which is the Light of Calibri to it. Each face is given under the name it was asked for by. A machine may have one weight of a family that Office has them all of, so it is the weights missing that are added.
fn for_a_deck(name: &str, office: &wordcraft_fonts::FontDb) {
    let deck = deckcraft_fonts::FontDb::global();
    if deck.has_family(name) {
        // What the machine has of it is read in first: with one face of a family loaded, the engine looks no further.
        deck.face(name, "Regular");
    }
    for from in [wordcraft_fonts::FontDb::global(), office] {
        if !from.has_family(name) {
            continue;
        }
        let has = deck.styles(name);
        for style in from.styles(name).into_iter().filter(|s| !has.iter().any(|h| h.eq_ignore_ascii_case(s))) {
            let face = from.face(name, &style);
            // One whose styles are along an axis has names of its own for them.
            match face.coords.is_empty() {
                true => drop(deck.add_face(face.shared(), face.index(), name, &style)),
                false => drop(deck.add_shared(face.shared())),
            }
        }
    }
}

/// The families for a Word document's pages: those it names, and the two Word borrows from. A Japanese face lacks characters of Simplified Chinese and a Chinese one all of Korean, and Word sets those in Microsoft YaHei and in Batang.
pub fn for_pages(bytes: &[u8]) -> Vec<String> {
    let (mut names, hangul) = names_in(bytes);
    let lacks = |c: char| names.iter().filter_map(|n| face(n, false, false)).any(|f| f.is_east_asian() && f.glyph_for(c) == 0);
    let lent: Vec<&str> = [(lacks('这'), "Microsoft YaHei"), (hangul && lacks('한'), "Batang")].into_iter().filter(|(lent, _)| *lent).map(|(_, name)| name).collect();
    names.extend(lent.into_iter().map(String::from));
    names
}

/// The families an Office file names, in its text, its styles and its theme. A theme names one for every script there is; those of East Asia are taken where the file has such letters.
pub fn named_in(bytes: &[u8]) -> Vec<String> {
    names_in(bytes).0
}

/// Those, and whether there is Korean in the file.
fn names_in(bytes: &[u8]) -> (Vec<String>, bool) {
    use std::io::Read as _;
    let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else { return (Vec::new(), false) };
    let mut names = std::collections::BTreeSet::new();
    let mut scripts = Vec::new();
    let (mut han, mut hangul) = (false, false);
    for i in 0..zip.len() {
        let mut text = Vec::new();
        let Ok(part) = zip.by_index(i) else { continue };
        if !part.name().ends_with(".xml") || part.take(64 << 20).read_to_end(&mut text).is_err() {
            continue;
        }
        let text = String::from_utf8_lossy(&text);
        for tag in text.split('<') {
            let (tag, said) = tag.split_once('>').unwrap_or((tag, ""));
            han = han || said.contains(|c| matches!(c, '\u{3041}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}'));
            hangul = hangul || said.contains(|c| matches!(c, '\u{ac00}'..='\u{d7a3}'));
            let word = |key: &str| tag.split_once(key).and_then(|(_, rest)| rest.split('"').next()).map(|n| n.replace("&amp;", "&"));
            if tag.starts_with("a:font ") {
                if ["Hans", "Hant", "Jpan", "Hang"].iter().any(|s| tag.contains(&format!("script=\"{s}\""))) {
                    scripts.extend(word("typeface=\""));
                }
            } else if tag.starts_with("w:rFonts ") {
                names.extend(["w:ascii=\"", "w:hAnsi=\"", "w:eastAsia=\"", "w:cs=\""].iter().filter_map(|k| word(k)));
            } else if tag.starts_with("name val=") || tag.starts_with("rFont val=") {
                names.extend(word("val=\""));
            } else if tag.starts_with("m:mathFont ") || tag.starts_with("m:oMath") {
                names.insert("Cambria Math".into());
            } else {
                names.extend(word("typeface=\""));
            }
        }
    }
    if han {
        names.extend(scripts);
    }
    (names.into_iter().filter(|n| !n.is_empty() && !n.starts_with('+')).collect(), hangul)
}

/// The faces read in, for the window's text, Word's pages and PowerPoint's slides.
pub fn read_in(cx: &App) {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        if let Err(e) = cx.text_system().add_fonts(FACES.iter().map(|f| Cow::Borrowed(*f)).collect()) {
            eprintln!("files: the Office faces did not load: {e}");
        }
        let db = wordcraft_fonts::FontDb::global();
        for face in FACES {
            db.add_shared(vec![std::sync::Arc::new(face)]);
            deckcraft_fonts::FontDb::global().add_shared(std::sync::Arc::new(face));
        }
        if let Some(face) = regional().iter().find(|f| db.has_family(f)) {
            db.face(face, "Regular");
        }
    });
    let waiting = std::mem::take(&mut *WAITING.lock().unwrap_or_else(|e| e.into_inner()));
    if waiting.is_empty() {
        return;
    }
    let (names, files): (Vec<String>, Vec<wordcraft_fonts::FontData>) = waiting.into_iter().unzip();
    // Lent as they lie on the disk: a face read in stays for the life of the app in any case, and each family comes here once.
    let files = files.into_iter().map(|file| Cow::Borrowed((**Box::leak(Box::new(file))).as_ref())).collect();
    if let Err(e) = cx.text_system().add_fonts(files) {
        eprintln!("files: Office's own faces did not load: {e}");
    }
    // What stood in for them is forgotten.
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).retain(|k, _| !names.iter().any(|n| n.eq_ignore_ascii_case(k)));
}

/// What a face named in a document is set in, once it has been asked.
static KNOWN: std::sync::LazyLock<Mutex<HashMap<SharedString, Option<SharedString>>>> = std::sync::LazyLock::new(Default::default);

/// The face to set a document's in: its own where the machine has it, else
/// the one drawn to its widths or nearest to it. None for one nothing here
/// stands in for, which is set in the window's own.
pub fn family(name: &SharedString, window: &Window) -> Option<SharedString> {
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    known
        .entry(name.clone())
        .or_insert_with(|| {
            let has = |f: &str| window.text_system().font_id(&font(f.to_string())).is_ok();
            if has(name) {
                return Some(name.clone());
            }
            let near: &[&str] = match name.to_lowercase().as_str() {
                "calibri" | "calibri light" | "aptos" | "aptos narrow" | "aptos display" | "candara" | "corbel" | "segoe ui" => &["Carlito"],
                "cambria" | "cambria math" | "constantia" => &["Caladea"],
                "arial" | "liberation sans" | "helvetica" => &["Helvetica", "Arial", "Liberation Sans"],
                "times new roman" | "times" | "liberation serif" => &["Times New Roman", "Times", "Liberation Serif"],
                "consolas" | "courier new" | "lucida console" => &["Menlo", "Consolas", "JetBrains Mono"],
                "宋体" | "simsun" | "nsimsun" | "新宋体" => &["Songti SC", "SimSun", "Noto Serif CJK SC"],
                "黑体" | "simhei" => &["Heiti SC", "SimHei", "Noto Sans CJK SC"],
                "楷体" | "kaiti" | "楷体_gb2312" => &["Kaiti SC", "KaiTi"],
                "仿宋" | "fangsong" | "仿宋_gb2312" => &["STFangsong", "FangSong"],
                "微软雅黑" | "microsoft yahei" | "等线" | "dengxian" => &["PingFang SC", "Microsoft YaHei", "Noto Sans CJK SC"],
                "ms gothic" | "ms pgothic" | "meiryo" | "yu gothic" | "游ゴシック" => &["Hiragino Sans", "Yu Gothic", "Noto Sans CJK JP"],
                "ms mincho" | "ms pmincho" | "yu mincho" | "游明朝" => &["Hiragino Mincho ProN", "Yu Mincho", "Noto Serif CJK JP"],
                _ => &[],
            };
            // The window knows a face by its English name, and a workbook may say 等线.
            let own = face(name, false, false).map(|f| f.family.clone()).filter(|f| has(f));
            own.or_else(|| near.iter().find(|f| has(f)).map(|f| f.to_string())).map(SharedString::from)
        })
        .clone()
}

/// Where a test is asked to leave the files it makes, to be opened in Office itself: `FILE_VIEW_MADE=<folder>`. A file is named for the tool it was made with.
#[cfg(test)]
pub fn leave(name: &str, ext: &str, bytes: &[u8]) {
    let Some(dir) = std::env::var_os("FILE_VIEW_MADE") else { return };
    let name: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).take(90).collect();
    std::fs::write(std::path::Path::new(&dir).join(format!("{}.{ext}", name.trim_matches('-'))), bytes).expect("the file is left");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_face_of_code_is_known_by_its_name_and_its_letters() {
        for code in ["Consolas", "Courier New", "Menlo", "JetBrains Mono", "Maple Mono NF CN", "Source Code Pro", "Cascadia Code", "SF Mono", "Fira Code"] {
            assert!(monospaced(code), "{code}");
        }
        for prose in ["Calibri", "Times New Roman", "Arial", "Monotype Corsiva", "SimSun", "MS Mincho", "MS Gothic", "PingFang SC", "No Such Face", ""] {
            assert!(!monospaced(prose), "{prose}");
        }
    }

    #[test]
    fn a_file_says_which_faces_it_names() {
        let write = |parts: &[(&str, &str)]| {
            use std::io::Write as _;
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            for (name, text) in parts {
                zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(text.as_bytes()).unwrap();
            }
            zip.finish().unwrap().into_inner()
        };
        let theme = r#"<a:latin typeface="Aptos"/><a:ea typeface=""/><a:font script="Hans" typeface="等线"/><a:font script="Thai" typeface="Angsana New"/>"#;
        let words = |t: &str| format!(r#"<w:rFonts w:ascii="Cambria" w:hAnsi="Cambria" w:eastAsia="SimSun"/><w:t>{t}</w:t>"#);
        assert_eq!(named_in(&write(&[("word/theme.xml", theme), ("word/document.xml", &words("a"))])), ["Aptos", "Cambria", "SimSun"]);
        assert_eq!(named_in(&write(&[("word/theme.xml", theme), ("word/document.xml", &words("窑"))])), ["Aptos", "Cambria", "SimSun", "等线"]);
        assert_eq!(named_in(&write(&[("xl/styles.xml", r#"<font><sz val="11"/><name val="Calibri"/></font>"#)])), ["Calibri"]);
        assert!(named_in(b"no zip").is_empty());
    }

    /// Where Office is here, a family of its own is read from it.
    #[test]
    fn offices_own_faces_are_read_from_it() {
        if crate::sys::office_fonts().is_none() {
            return;
        }
        let at = std::time::Instant::now();
        bring(["Calibri", "No Such Face"], For::Word);
        eprintln!("listed and read in {:?}", at.elapsed());
        let face = wordcraft_fonts::FontDb::global().face("Calibri", "Bold");
        assert_eq!((face.family.as_str(), face.style.as_str()), ("Calibri", "Bold"));
        bring(["Calibri Light", "等线", "微软雅黑", "Microsoft YaHei"], For::Deck);
        let deck = deckcraft_fonts::FontDb::global();
        for name in ["Calibri Light", "等线", "微软雅黑", "Microsoft YaHei"] {
            let (plain, bold) = (deck.face(name, "Regular"), deck.face(name, "Bold"));
            assert_eq!((plain.family.as_str(), bold.family.as_str()), (name, name));
            if name != "Calibri Light" {
                assert_eq!((plain.weight, bold.weight), (400.0, 700.0), "{name}");
            }
        }
    }
}
