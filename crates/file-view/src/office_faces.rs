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
//!
//! For what is still not here there are the faces the document carries
//! (`embedded.rs`), then the open faces drawn to the widths of Office's
//! (`file_core::look_alikes`), where the person has fetched them.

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

/// The open faces drawn to the widths of Office's, where the person has them (`file_core::look_alikes`).
static LOOK_ALIKES: Mutex<Option<Option<&'static wordcraft_fonts::FontDb>>> = Mutex::new(None);

fn look_alikes() -> Option<&'static wordcraft_fonts::FontDb> {
    *LOOK_ALIKES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(|| file_core::look_alikes::folder().map(|dir| &*Box::leak(Box::new(wordcraft_fonts::FontDb::with_font_dirs(vec![dir])))))
}

/// How many times faces came while the app ran: a pane laid out at another count lays its file out anew.
static ARRIVALS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn arrivals() -> usize {
    ARRIVALS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Aptos has come, or the open faces: the documents already open are given what they went without, and are laid out anew.
pub fn arrived(cx: &mut App) {
    *OFFICES.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *LOOK_ALIKES.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let wanting: Vec<(For, String)> = {
        let mut brought = BROUGHT.lock().unwrap_or_else(|e| e.into_inner());
        let wanting = brought.iter().filter(|b| !b.met).map(|b| (b.to, b.name.clone())).collect();
        brought.retain(|b| b.met);
        wanting
    };
    for (to, name) in wanting {
        bring([name], to);
    }
    read_in(cx);
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).clear();
    ARRIVALS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    cx.refresh_windows();
}

/// What a face named in a document is set in here, in words: none where it is here itself, or came with the document.
pub fn set_in(name: &str) -> Option<String> {
    let name = name.trim();
    if !name.contains(char::is_alphanumeric) || lent(name) || wordcraft_fonts::FontDb::global().has_family(name) || offices().is_some_and(|db| db.has_family(name)) {
        return None;
    }
    let open = wordcraft_fonts::word::stand_in(name).filter(|open| look_alikes().is_some_and(|db| db.has_family(open)));
    let face = open.map(String::from).unwrap_or_else(|| wordcraft_fonts::word::resolve(name, false, false).face.legacy_family.clone());
    Some(crate::i18n::tf("{name} is shown in {face}.", &[("name", &name), ("face", &face)]))
}

/// The families a list of faces offers past this machine's own: those Office has, and those of Office's that an open face stands in for here. Each by Office's name, which is what a file is to say.
pub fn families() -> Vec<String> {
    let mut all = offices().map(|db| db.families()).unwrap_or_default();
    if let Some(db) = look_alikes() {
        all.extend(wordcraft_fonts::word::STAND_INS.iter().filter(|(_, open)| db.has_family(open)).map(|(name, _)| name.to_string()));
    }
    all
}

/// Whether a family is only here to stand in for one of Office's, and is offered in no list: written in a file, its name would be a face the next computer does not have.
pub fn stands_in(name: &str) -> bool {
    ["Carlito", "Caladea"].contains(&name) || wordcraft_fonts::word::STAND_INS.iter().any(|(_, open)| *open == name)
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

/// A family asked for, for whom, and whether it was had as itself: one that was not is looked for again when faces come.
struct Brought {
    to: For,
    name: String,
    met: bool,
}

static BROUGHT: Mutex<Vec<Brought>> = Mutex::new(Vec::new());

/// Reads in the families of these names that Office has and this machine lacks, and for those neither has the open face drawn to their widths. Off the main thread at a document's opening.
pub fn bring<S: AsRef<str>>(names: impl IntoIterator<Item = S>, to: For) {
    for name in names {
        let name = name.as_ref().trim();
        let mut brought = BROUGHT.lock().unwrap_or_else(|e| e.into_inner());
        if name.is_empty() || brought.iter().any(|b| b.to == to && b.name.eq_ignore_ascii_case(name)) {
            continue;
        }
        let own = wordcraft_fonts::FontDb::global();
        let office = offices().filter(|db| db.has_family(name));
        let met = office.is_some() || own.has_family(name);
        // Held till its faces are in: another file opened at once finds all of them or waits, never some.
        brought.push(Brought { to, name: name.to_string(), met });
        if met {
            if to == For::Deck {
                for_a_deck(name, name, office);
            } else if let Some(office) = office {
                for_text(name, office, to);
            }
        } else if let Some((open, faces)) = wordcraft_fonts::word::stand_in(name).zip(look_alikes()).filter(|(open, db)| db.has_family(open)) {
            match to {
                For::Deck => for_a_deck(open, open, Some(faces)),
                _ => for_text(open, faces, to),
            }
        }
    }
}

/// A family for Word's pages or a workbook's cells, the styles of it this machine lacks.
fn for_text(name: &str, from: &wordcraft_fonts::FontDb, to: For) {
    let own = wordcraft_fonts::FontDb::global();
    // What the machine has of it, read in now: a family with one face loaded is never looked for further.
    let has: Vec<String> = if own.has_family(name) {
        own.face(name, "Regular");
        own.styles(name)
    } else {
        Vec::new()
    };
    if to == For::Sheet && !has.is_empty() {
        return;
    }
    let mut files: Vec<wordcraft_fonts::FontData> = Vec::new();
    for style in from.styles(name).into_iter().filter(|s| !has.iter().any(|h| h.eq_ignore_ascii_case(s))) {
        let face = from.face(name, &style);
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

/// The faces a document carries, for those of its names that neither this machine nor Office has. They are never listed or installed, and are gone with the app.
pub fn lend(faces: Vec<crate::embedded::Face>, to: For) {
    for face in faces {
        let name = face.name.trim();
        if name.is_empty() || offices().is_some_and(|db| db.has_family(name)) {
            continue;
        }
        let mut lent = LENT.lock().unwrap_or_else(|e| e.into_inner());
        // A family begun by a document takes its other styles too.
        if !lent.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            if wordcraft_fonts::FontDb::global().has_family(name) {
                continue;
            }
            lent.push(name.to_string());
        }
        drop(lent);
        let data: wordcraft_fonts::FontData = std::sync::Arc::new(face.data);
        if to == For::Deck {
            deckcraft_fonts::FontDb::global().add_face(data, 0, name, face.style);
        } else {
            wordcraft_fonts::FontDb::global().add_named(data, name);
        }
    }
}

/// The families that came with a document, which are its own and in no list.
static LENT: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn lent(name: &str) -> bool {
    LENT.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|n| n.eq_ignore_ascii_case(name.trim()))
}

/// A family for the slides. DeckCraft knows a family by one name, the newest its file gives in English; a deck may as well say 微软雅黑, or Calibri Light, which is the Light of Calibri to it. Each face is given under the name it was asked for by. A machine may have one weight of a family that Office has them all of, so it is the weights missing that are added.
fn for_a_deck(name: &str, under: &str, office: Option<&wordcraft_fonts::FontDb>) {
    let deck = deckcraft_fonts::FontDb::global();
    if deck.has_family(under) {
        // What the machine has of it is read in first: with one face of a family loaded, the engine looks no further.
        deck.face(under, "Regular");
    }
    for from in std::iter::once(wordcraft_fonts::FontDb::global()).chain(office) {
        if !from.has_family(name) {
            continue;
        }
        let has = deck.styles(under);
        for style in from.styles(name).into_iter().filter(|s| !has.iter().any(|h| h.eq_ignore_ascii_case(s))) {
            let face = from.face(name, &style);
            // One whose styles are along an axis has names of its own for them.
            match face.coords.is_empty() {
                true => drop(deck.add_face(face.shared(), face.index(), under, &style)),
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
    });
    engines_ready();
    lent_to_the_window(cx);
}

/// The faces the app carries, given to the engines: what a document is laid out in, on whichever thread does it.
pub fn engines_ready() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        let _ = deckcraft_fonts::STAND_IN.set(wordcraft_fonts::word::stand_in);
        let db = wordcraft_fonts::FontDb::global();
        for face in FACES {
            db.add_shared(vec![std::sync::Arc::new(face)]);
            deckcraft_fonts::FontDb::global().add_shared(std::sync::Arc::new(face));
        }
        if let Some(face) = regional().iter().find(|f| db.has_family(f)) {
            db.face(face, "Regular");
        }
    });
}

/// The same for the window alone: what a document brought, from the thread it was read on.
fn lent_to_the_window(cx: &App) {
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
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).retain(|k, _| !names.iter().any(|n| n.eq_ignore_ascii_case(k) || wordcraft_fonts::word::stand_in(k).is_some_and(|s| s.eq_ignore_ascii_case(n))));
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
            if let Some(open) = wordcraft_fonts::word::stand_in(name).filter(|f| has(f)) {
                return Some(open.into());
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

    /// How often each face is named in a file's parts, by the attributes that name one.
    fn named(bytes: &[u8]) -> std::collections::BTreeMap<String, usize> {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut found = std::collections::BTreeMap::new();
        for at in 0..zip.len() {
            let mut file = zip.by_index(at).unwrap();
            let (part, mut text) = (file.name().to_string(), String::new());
            if !part.ends_with(".xml") || part.contains("fontTable") || std::io::Read::read_to_string(&mut file, &mut text).is_err() {
                continue;
            }
            for key in ["w:ascii=\"", "w:hAnsi=\"", "w:eastAsia=\"", "w:asciiTheme=\"", "typeface=\"", "<name val=\"", "<rFont val=\""] {
                for rest in text.split(key).skip(1) {
                    *found.entry(rest.split('"').next().unwrap().to_string()).or_insert(0) += 1;
                }
            }
        }
        found
    }

    /// A face that is not on this machine is shown in another, and its own name stays in the file: what is typed in it is in it too, and no file ever says what stood in.
    #[test]
    fn a_file_keeps_the_names_of_faces_that_are_not_here() {
        use serde_json::json;
        let absent = "Alkaline Absent";
        let check = |kind: &str, bytes: &[u8], least: usize| {
            let found = named(bytes);
            assert!(found.get(absent).is_some_and(|n| *n >= least), "{kind}: {found:?}");
            assert!(found.keys().all(|name| !stands_in(name)), "{kind}: {found:?}");
        };
        let mut s = wordcraft_engine::Session::new(wordcraft_doc::Document::from_text("One two"));
        let mut run = |id: &str, with: serde_json::Value| s.run(id, &with).unwrap_or_else(|e| panic!("{id}: {e}"));
        run("select.all", json!({}));
        run("format.font", json!({ "name": absent }));
        let first = wordcraft_docx::write(&s.doc).unwrap();
        // Opened anew, typed in and made bold, and saved.
        let mut s = wordcraft_engine::Session::new(wordcraft_docx::read(&first).unwrap());
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": " three"})).unwrap();
        s.run("select.text", &json!({"text": "two"})).unwrap();
        s.run("format.bold", &json!({})).unwrap();
        check("Word", &wordcraft_docx::write(&s.doc).unwrap(), 3);

        let mut book = crate::sheet::data::Data::new(crate::sheet::data::blank("/tmp/x.xlsx".as_ref())).0;
        book.put(vec![(0, 0, "one".into())]).unwrap();
        let b = book.book_mut().unwrap();
        b.run("home.fontName", json!({"range": "A1", "name": absent})).unwrap();
        let first = gridcraft_engine::io::save_bytes(b.wb(), "x.xlsx").unwrap();
        let mut b = crate::sheet::data::BookData::new(gridcraft_engine::DocState::new(gridcraft_engine::io::open_bytes("x.xlsx", &first).unwrap().0, None, String::new()));
        b.run("home.bold", json!({"range": "A1"})).unwrap();
        check("Excel", &gridcraft_engine::io::save_bytes(b.wb(), "x.xlsx").unwrap(), 1);
    }

    /// What a save makes of the faces in a file of one's own: `FILE_VIEW_FACES=<a .docx or an .xlsx>`.
    #[test]
    #[ignore = "wants a file"]
    fn the_faces_of_a_file_before_and_after() {
        for path in std::env::var("FILE_VIEW_FACES").unwrap().split(':') {
            let bytes = std::fs::read(path).unwrap();
            let after = if path.ends_with("docx") {
                let mut s = wordcraft_engine::Session::new(wordcraft_docx::read(&bytes).unwrap());
                s.run("caret.docEnd", &serde_json::json!({})).unwrap();
                s.run("text.insert", &serde_json::json!({"text": "x"})).unwrap();
                wordcraft_docx::write(&s.doc).unwrap()
            } else {
                gridcraft_engine::io::save_bytes(&gridcraft_engine::io::open_bytes(path, &bytes).unwrap().0, path).unwrap()
            };
            let (was, now) = (named(&bytes), named(&after));
            println!("{path}");
            for name in was.keys().chain(now.keys()).collect::<std::collections::BTreeSet<_>>() {
                println!("  {name}: {} -> {}", was.get(name).unwrap_or(&0), now.get(name).unwrap_or(&0));
            }
        }
    }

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

    /// Every open face drawn to the widths of one of Office's, beside it: the same words are set in both, as Word sets them, and where the lines break and how tall they are is compared. Wants Office here, a folder of the open faces and the pairs (`OFFICE_PAIRS`, a line each, a tab between): `cargo test -p file-view beside_offices_own -- --ignored --nocapture`.
    #[test]
    #[ignore = "wants Office and a folder of faces"]
    fn beside_offices_own() {
        let (Ok(folder), Ok(pairs)) = (std::env::var("OFFICE_PAIRS_FACES"), std::env::var("OFFICE_PAIRS")) else { return };
        let ours = wordcraft_fonts::FontDb::with_font_dirs(vec![folder.into()]);
        let own = wordcraft_fonts::FontDb::global();
        let words = "Quarterly revenue rose 12.5% to $4,318,207 (up from $3.8m), exceeding the board's forecast; costs fell by 7/10 of a point. “Why now?” asked Jörg Müller & Zoë—the CFO's deputy—before the vote on 18 December 2026. A quick brown fox jumps over the lazy dog, vexing WAVE, AVATAR, Type, fjord, office, affluent and fifth. ".repeat(12);
        let lines = |family: &str, bold: bool, italic: bool| -> (Vec<(usize, usize)>, f32) {
            let mut s = wordcraft_engine::Session::new(wordcraft_doc::Document::default());
            for (id, with) in [("format.font", serde_json::json!({"name": family})), ("format.bold", serde_json::json!({"on": bold})), ("format.italic", serde_json::json!({"on": italic}))] {
                if id == "format.font" || (id == "format.bold" && bold) || (id == "format.italic" && italic) {
                    s.run(id, &with).unwrap();
                }
            }
            s.run("text.insert", &serde_json::json!({"text": words})).unwrap();
            let layout = s.layout();
            let start = s.doc.start_of(wordcraft_doc::StoryRef::Body);
            let (mut breaks, mut was, mut tall) = (Vec::new(), None, 0.);
            for off in words.char_indices().map(|(at, _)| at) {
                let mut at = start.clone();
                at.off = off;
                let Some(c) = layout.caret_on(&at, 0) else { continue };
                let line = (c.page, (c.top * 100.) as i64);
                if was != Some(line) {
                    if breaks.len() == 1 {
                        tall = c.top;
                    }
                    was = Some(line);
                    breaks.push((c.page, off));
                }
            }
            (breaks, tall)
        };
        for pair in std::fs::read_to_string(pairs).unwrap().lines() {
            let Some((theirs, open)) = pair.split_once('\t') else { continue };
            let here = own.has_family(theirs) || offices().is_some_and(|db| db.has_family(theirs));
            if !here || !ours.has_family(open) {
                println!("{theirs}\t{open}\t{}", if here { "no open face" } else { "not here to compare" });
                continue;
            }
            bring([theirs], For::Word);
            for style in ours.styles(open) {
                own.add_shared(vec![ours.face(open, &style).shared()]);
            }
            let theirs_has = offices().filter(|db| db.has_family(theirs)).unwrap_or(own).styles(theirs);
            for (style, bold, italic) in [("Regular", false, false), ("Bold", true, false), ("Italic", false, true), ("Bold Italic", true, true)] {
                if !theirs_has.iter().any(|s| s.eq_ignore_ascii_case(style)) || !ours.styles(open).iter().any(|s| s.eq_ignore_ascii_case(style)) {
                    continue;
                }
                let (a, b) = (lines(theirs, bold, italic), lines(open, bold, italic));
                let same = a.0.iter().filter(|x| b.0.contains(x)).count();
                println!("{theirs}\t{open}\t{style}\t{same} of {} lines\theight {:.2} {:.2}", a.0.len(), a.1, b.1);
            }
        }
    }
}
