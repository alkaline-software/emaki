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
use wordcraft_fonts::missing::{self, By, Here, Kind, Said};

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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum For {
    Word,
    Deck,
    /// A workbook's text is the window's own.
    Sheet,
}

impl For {
    fn rule(self) -> By {
        match self {
            For::Word => By::Word,
            For::Deck => By::Deck,
            For::Sheet => By::Sheet,
        }
    }

    /// Whose tool or list this is, by its name.
    pub fn of(id: &str) -> Self {
        match id.split('-').next() {
            Some("deck") => For::Deck,
            Some("sheet") => For::Sheet,
            _ => For::Word,
        }
    }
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
    anew(cx);
}

/// What was asked for and was not here is asked for again, and every open document laid out in what there is.
fn anew(cx: &mut App) {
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
    PUT.lock().unwrap_or_else(|e| e.into_inner()).1.clear();
    ARRIVALS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    cx.refresh_windows();
}

/// A face installed or taken out while the app runs is taken up without a restart: the system tells of it, and the font folders are read again off the main thread. Listened for from the first document that asked for a face.
fn watch(cx: &App) {
    use futures::StreamExt as _;
    const QUIET: std::time::Duration = std::time::Duration::from_millis(400);
    static LISTENS: OnceLock<()> = OnceLock::new();
    if LISTENS.set(()).is_err() {
        return;
    }
    let (told, mut heard) = futures::channel::mpsc::unbounded();
    crate::sys::when_fonts_change(move || drop(told.unbounded_send(())));
    cx.spawn(async move |cx| {
        while heard.next().await.is_some() {
            // A family of many files is told of file by file: looked for once they are all there, or after some seconds of them.
            for _ in 0..10 {
                cx.background_executor().timer(QUIET).await;
                let mut more = false;
                while heard.try_recv().is_ok() {
                    more = true;
                }
                if !more {
                    break;
                }
            }
            let came = cx
                .background_executor()
                .spawn(async {
                    let (word, deck) = (wordcraft_fonts::FontDb::global(), deckcraft_fonts::FontDb::global());
                    // Laid out anew only where one that was asked for has come.
                    (word.look_again() | deck.look_again()) && BROUGHT.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|b| !b.met && word.has_family(&b.name))
                })
                .await;
            if came {
                cx.update(|cx| {
                    // The window forgets which faces it did not find.
                    let _ = cx.text_system().add_fonts(Vec::new());
                    anew(cx);
                });
            }
        }
    })
    .detach();
}

/// What a face named in a document is set in here, in words: none where it is here itself, or came with the document. By the rule of the program whose files have asked for it, where no pane says which.
pub fn set_in(name: &str) -> Option<String> {
    let to = BROUGHT.lock().unwrap_or_else(|e| e.into_inner()).iter().rev().find(|b| b.name.eq_ignore_ascii_case(name.trim())).map_or(For::Word, |b| b.to);
    set_in_for(name, to)
}

/// The same for a pane of this kind: each of the three programs has a rule of its own for a face that is not here.
pub fn set_in_for(name: &str, to: For) -> Option<String> {
    let name = name.trim();
    if !name.contains(char::is_alphanumeric) || lent(name) || wordcraft_fonts::FontDb::global().has_family(name) || offices().is_some_and(|db| db.has_family(name)) {
        return None;
    }
    let open = wordcraft_fonts::word::stand_in(name).filter(|open| look_alikes().is_some_and(|db| db.has_family(open)));
    let face = open.map(String::from).unwrap_or_else(|| match to {
        For::Word => wordcraft_fonts::word::resolve(name, false, false).face.legacy_family.clone(),
        For::Deck => deckcraft_fonts::FontDb::global().face(name, "Regular").family.clone(),
        For::Sheet => in_cells(name),
    });
    Some(crate::i18n::tf("{name} is shown in {face}.", &[("name", &name), ("face", &face)]))
}

/// Whether any of the faces there are to draw with has a family: this machine's, Office's own, or the open ones fetched.
fn anywhere(name: &str) -> bool {
    [Some(wordcraft_fonts::FontDb::global()), offices(), look_alikes()].into_iter().flatten().any(|db| db.has_family(name))
}

/// The face Office takes for one that is not here, by its rule for this kind of file and by what the file said of it. None for one of Office's own, which has faces that stand in for it.
fn in_place(name: &str, to: For, east: bool) -> Option<String> {
    if wordcraft_fonts::word::near(name).next().is_some() {
        return None;
    }
    let has = |f: &str| anywhere(f) || wordcraft_fonts::word::near(f).next().is_some();
    let eastern = |f: &str| wordcraft_fonts::word::is_east_asian_name(f) || face(f, false, false).is_some_and(|f| f.is_east_asian());
    let put = missing::in_place(to.rule(), name, missing::said(to.rule(), name).as_ref(), east, &Here { has: &has, eastern: &eastern });
    Some(regular_of(put))
}

/// A family whose weights are numbers has no Regular: its W4 is one, on a scale where W1 is 100. The name that face goes by.
fn regular_of(family: String) -> String {
    let own = wordcraft_fonts::FontDb::global();
    if !own.has_family(&family) {
        return family;
    }
    let styles = own.styles(&family);
    if styles.iter().any(|s| s.eq_ignore_ascii_case("Regular")) {
        return family;
    }
    ["W04", "W4"].into_iter().find(|w| styles.iter().any(|s| s == w)).map(|w| format!("{family} {w}")).filter(|f| own.has_family(f)).unwrap_or(family)
}

/// What has been worked out of names that are not here, let go when faces come or a file says more of its own.
type PutFor = HashMap<(For, String, bool), Option<String>>;
static PUT: std::sync::LazyLock<Mutex<(u64, PutFor)>> = std::sync::LazyLock::new(Default::default);

fn put_for(key: (For, String, bool), find: impl FnOnce() -> Option<String>) -> Option<String> {
    let told = missing::told();
    {
        let mut kept = PUT.lock().unwrap_or_else(|e| e.into_inner());
        if kept.0 != told {
            *kept = (told, HashMap::new());
        }
        if let Some(put) = kept.1.get(&key) {
            return put.clone();
        }
    }
    let put = find();
    let mut kept = PUT.lock().unwrap_or_else(|e| e.into_inner());
    if kept.0 == told {
        kept.1.insert(key, put.clone());
    }
    put
}

/// The family of a slide's letters whose own is not here (`deckcraft_fonts::IN_PLACE`): one the engine has.
fn on_a_slide(name: &str, east: bool) -> Option<String> {
    let name = name.trim();
    put_for((For::Deck, name.to_lowercase(), east), || {
        let deck = deckcraft_fonts::FontDb::global();
        let put = in_place(name, For::Deck, east);
        // One of Office's own has substitutes in the engine, which are for Latin letters.
        if put.is_none() && !east && !deckcraft_fonts::substitutes(name).is_empty() {
            return None;
        }
        let put = put.unwrap_or_else(|| name.to_string());
        if deck.has_family(&put) {
            return Some(put);
        }
        wordcraft_fonts::word::near(&put).find(|f| deck.has_family(f)).map(String::from)
    })
}

/// The family a cell's words are set in, for one named in a workbook: its own where it is here, else what stands in for it, else what Excel takes for it. What is measured, painted and printed goes by this one answer.
pub fn in_cells(name: &str) -> String {
    let name = name.trim();
    put_for((For::Sheet, name.to_lowercase(), false), || {
        let first = |name: &str| if anywhere(name) { Some(name.to_string()) } else { wordcraft_fonts::word::stand_in(name).into_iter().chain(near_in_cells(name).iter().copied()).chain(wordcraft_fonts::word::near(name)).find(|f| anywhere(f)).map(String::from) };
        first(name).or_else(|| first(&in_place(name, For::Sheet, false)?))
    })
    .unwrap_or_else(|| name.to_string())
}

/// Whether something fetched in the settings would set a face as it is: Aptos from Microsoft, or the open face drawn to its widths.
pub fn fetched(name: &str) -> bool {
    let name = name.trim();
    // By what was found at the first asking: this is asked while a frame is built.
    let aptos = name.get(..5).is_some_and(|n| n.eq_ignore_ascii_case("aptos")) && !offices().is_some_and(|db| db.has_family("Aptos"));
    aptos || wordcraft_fonts::word::stand_in(name).is_some() && look_alikes().is_none()
}

/// The families a list of faces offers past this machine's own: those Office has, and those of Office's that an open face stands in for here. Each by Office's name, which is what a file is to say.
pub fn families() -> Vec<String> {
    let mut all = offices().map(|db| db.families()).unwrap_or_default();
    if let Some(db) = look_alikes() {
        all.extend(wordcraft_fonts::word::STAND_INS.iter().filter(|(_, open)| db.has_family(open)).map(|(name, _)| name.to_string()));
    }
    all
}

/// The faces a list of them is made from: this machine's, those Office keeps for itself, and Office's names an open face stands in for here.
pub(crate) fn listed() -> Vec<wordcraft_fonts::InstalledFace> {
    let mut all = wordcraft_fonts::FontDb::global().installed();
    all.extend(offices().map(|db| db.installed()).unwrap_or_default());
    all.retain(|f| !f.family.starts_with('.') && !stands_in(&f.family));
    if let Some(db) = look_alikes() {
        let theirs: Vec<_> = wordcraft_fonts::word::STAND_INS.iter().filter(|(name, open)| db.has_family(open) && !all.iter().any(|f| f.family.eq_ignore_ascii_case(name) || f.legacy.eq_ignore_ascii_case(name))).collect();
        all.extend(theirs.into_iter().map(|(name, _)| wordcraft_fonts::InstalledFace { family: name.to_string(), style: "Regular".into(), legacy: name.to_string(), local: Vec::new(), styles: Vec::new(), fixed: false, weight: 400., italic: false }));
    }
    all
}

/// Whether a family is only here to stand in for one of Office's, and is offered in no list: written in a file, its name would be a face the next computer does not have.
pub fn stands_in(name: &str) -> bool {
    ["Carlito", "Caladea"].contains(&name) || wordcraft_fonts::word::STAND_INS.iter().any(|(_, open)| *open == name)
}

/// The face of a family for measuring with: this machine's, Office's own, or one of the open faces fetched, by its own name. None where none has it.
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
    [offices(), look_alikes()].into_iter().flatten().find(|db| db.has_family(name)).map(|db| db.face(name, style))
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

/// Faces to give to the window at the next `read_in`, which is on the main thread.
static WAITING: Mutex<Vec<wordcraft_fonts::FontData>> = Mutex::new(Vec::new());

/// A family asked for, for whom, and whether it was had as itself: one that was not is looked for again when faces come.
struct Brought {
    to: For,
    name: String,
    met: bool,
}

static BROUGHT: Mutex<Vec<Brought>> = Mutex::new(Vec::new());

/// Reads in the families of these names that Office has and this machine lacks, and for those neither has the open face drawn to their widths, or what Office takes for them. Off the main thread at a document's opening.
pub fn bring<S: AsRef<str>>(names: impl IntoIterator<Item = S>, to: For) {
    let lacking = bring_in(names, to);
    if lacking.is_empty() {
        return;
    }
    // The other name a file gives a face is Office's first choice, so it is here before the choice is made.
    bring_in(lacking.iter().filter_map(|name| missing::said(to.rule(), name)?.alt), to);
    let puts: Vec<String> = lacking.iter().filter(|name| !lent(name)).flat_map(|name| [false, true].into_iter().filter(|east| !east || to == For::Deck).filter_map(move |east| in_place(name, to, east))).collect();
    bring_in(puts, to);
    PUT.lock().unwrap_or_else(|e| e.into_inner()).1.clear();
}

/// Those of the names that are not here as themselves, the rest read in.
fn bring_in<S: AsRef<str>>(names: impl IntoIterator<Item = S>, to: For) -> Vec<String> {
    let mut lacking = Vec::new();
    for name in names {
        let name = name.as_ref().trim();
        let mut brought = BROUGHT.lock().unwrap_or_else(|e| e.into_inner());
        if name.is_empty() {
            continue;
        }
        if let Some(was) = brought.iter().find(|b| b.to == to && b.name.eq_ignore_ascii_case(name)) {
            if !was.met {
                lacking.push(name.to_string());
            }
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
        } else {
            lacking.push(name.to_string());
        }
    }
    lacking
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
    let mut files: Vec<(wordcraft_fonts::FontData, u32)> = Vec::new();
    for style in from.styles(name).into_iter().filter(|s| !has.iter().any(|h| h.eq_ignore_ascii_case(s))) {
        let face = from.face(name, &style);
        // One file may hold several of the styles.
        if !files.iter().any(|(f, at)| std::ptr::eq((**f).as_ref(), face.data()) && (*at == face.index() || to != For::Sheet)) {
            files.push((face.shared(), face.index()));
        }
    }
    match to {
        // The window takes the first face of a file alone, and PMingLiU is the second of MingLiU's.
        For::Sheet => WAITING.lock().unwrap_or_else(|e| e.into_inner()).extend(files.into_iter().map(|(file, at)| match at {
            0 => file,
            _ => alone((*file).as_ref(), at).map_or(file, |one| std::sync::Arc::new(one)),
        })),
        _ => drop(own.add_shared(files.into_iter().map(|(file, _)| file).collect())),
    }
}

/// One face of a file that holds several, as a file of its own.
fn alone(file: &[u8], at: u32) -> Option<Vec<u8>> {
    let long = |from: usize| Some(u32::from_be_bytes(file.get(from..from.checked_add(4)?)?.try_into().ok()?) as usize);
    if !file.starts_with(b"ttcf") || at as usize >= long(8)? {
        return None;
    }
    let head = long(12 + 4 * at as usize)?;
    let tables = usize::from(u16::from_be_bytes(file.get(head.checked_add(4)?..head + 6)?.try_into().ok()?));
    let mut one = file.get(head..head.checked_add(12 + 16 * tables)?)?.to_vec();
    for n in 0..tables {
        let entry = 12 + 16 * n;
        let (from, len) = (long(head + entry + 8)?, long(head + entry + 12)?);
        let lies = u32::try_from(one.len()).ok()?;
        one[entry + 8..entry + 12].copy_from_slice(&lies.to_be_bytes());
        one.extend_from_slice(file.get(from..from.checked_add(len)?)?);
        one.resize(one.len().next_multiple_of(4), 0);
    }
    Some(one)
}

/// The faces a document carries, for those of its names that neither this machine nor Office has. They are never listed or installed, and are gone with the app.
pub fn lend_from(bytes: &[u8], to: For) {
    let faces = crate::embedded::faces(bytes, |name, style| {
        if name.is_empty() || offices().is_some_and(|db| db.has_family(name)) {
            return false;
        }
        let lent = LENT.lock().unwrap_or_else(|e| e.into_inner());
        let mut of_it = lent.iter().filter(|l| l.1.eq_ignore_ascii_case(name)).peekable();
        // A family begun by a document takes its other styles too, each once.
        match of_it.peek() {
            Some(_) => !of_it.any(|l| l.0 == to && l.2 == style),
            None => !wordcraft_fonts::FontDb::global().has_family(name),
        }
    });
    for face in faces {
        let name = face.name.trim();
        LENT.lock().unwrap_or_else(|e| e.into_inner()).push((to, name.to_string(), face.style));
        let data: wordcraft_fonts::FontData = std::sync::Arc::new(face.data);
        if to == For::Deck {
            deckcraft_fonts::FontDb::global().add_face(data, 0, name, face.style);
        } else {
            wordcraft_fonts::FontDb::global().add_named(data, name);
        }
    }
}

/// What came with documents, for whom, by family and style: they are the documents' own and in no list.
static LENT: Mutex<Vec<(For, String, &'static str)>> = Mutex::new(Vec::new());

pub fn lent(name: &str) -> bool {
    LENT.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|l| l.1.eq_ignore_ascii_case(name.trim()))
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

/// The families for a Word document's pages: those it names, and the ones Word borrows from. A Japanese face lacks characters of Simplified Chinese and a Chinese one all of Korean, and Word sets those in Microsoft YaHei and in Batang; beside a Latin face it sets Chinese in SimSun. What the file says of its faces is kept for those that are not here.
pub fn for_pages(bytes: &[u8]) -> Vec<String> {
    if bytes.starts_with(b"{\\rtf") {
        keep(said_in_rtf(bytes), For::Word);
        return Vec::new();
    }
    let Named { mut names, said, east, han, hangul } = names_in(bytes);
    keep(said, For::Word);
    let lacks = |c: char| names.iter().filter_map(|n| face(n, false, false)).any(|f| f.is_east_asian() && f.glyph_for(c) == 0);
    let latin = east.is_empty() || east.iter().any(|n| !wordcraft_fonts::word::is_east_asian_name(n) && !face(n, false, false).is_some_and(|f| f.is_east_asian()));
    let mut lent: Vec<&str> = Vec::new();
    if lacks('这') {
        lent.push("Microsoft YaHei");
    }
    if hangul && (latin || lacks('한')) {
        lent.push("Batang");
    }
    lent.extend(missing::lent(false).filter(|_| han && latin));
    names.extend(lent.into_iter().map(String::from));
    names
}

/// The families an Office file names, in its text, its styles and its theme. A theme names one for every script there is; those of East Asia are taken where the file has such letters. What it says of them beside their names is kept for those that are not here.
pub fn named_in(bytes: &[u8], to: For) -> Vec<String> {
    let Named { mut names, said, han, hangul, .. } = names_in(bytes);
    keep(said, to);
    // What Excel lends the Chinese and the Korean of a cell in a Latin face (`behind`).
    if to == For::Sheet {
        let theirs = [(han, false), (hangul, true)].into_iter().filter(|(there, _)| *there).filter_map(|(_, hangul)| wordcraft_fonts::missing::lent(hangul)).map(String::from);
        let theirs: Vec<String> = theirs.collect();
        // To the engine too, which says what is lent: Office's own is read in for the window alone.
        bring(&theirs, For::Word);
        names.extend(theirs.into_iter().filter(|f| !names.contains(f)).collect::<Vec<_>>());
    }
    names
}

/// Keeps what a file says of its faces, for those that are not here.
fn keep(said: Vec<(String, Said)>, to: For) {
    for (name, said) in said {
        missing::say(to.rule(), &name, said);
    }
}

/// What a file says of faces.
#[derive(Default)]
struct Named {
    names: Vec<String>,
    /// Of a face beside its name, in the order it is met.
    said: Vec<(String, Said)>,
    /// Those named for the letters of East Asia.
    east: Vec<String>,
    /// Whether there are such letters, and Korean ones among them.
    han: bool,
    hangul: bool,
}

fn names_in(bytes: &[u8]) -> Named {
    use std::io::Read as _;
    let mut it = Named::default();
    let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else { return it };
    let mut names = std::collections::BTreeSet::new();
    let mut scripts = Vec::new();
    for i in 0..zip.len() {
        let mut text = Vec::new();
        let Ok(part) = zip.by_index(i) else { continue };
        let path = part.name().to_string();
        if !path.ends_with(".xml") || part.take(64 << 20).read_to_end(&mut text).is_err() {
            continue;
        }
        let text = String::from_utf8_lossy(&text);
        if path == "word/fontTable.xml" {
            it.said.extend(missing::table(&text));
        }
        // A workbook's font, a tag for each thing said of it.
        let mut cell: Option<(String, Said)> = None;
        for tag in text.split('<') {
            let (tag, said) = tag.split_once('>').unwrap_or((tag, ""));
            it.han = it.han || said.contains(|c| matches!(c, '\u{3041}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}'));
            it.hangul = it.hangul || said.contains(|c| matches!(c, '\u{ac00}'..='\u{d7a3}'));
            let word = |key: &str| tag.split_once(key).and_then(|(_, rest)| rest.split('"').next()).map(|n| n.replace("&amp;", "&"));
            if tag.starts_with("a:font ") {
                if ["Hans", "Hant", "Jpan", "Hang"].iter().any(|s| tag.contains(&format!("script=\"{s}\""))) {
                    scripts.extend(word("typeface=\""));
                }
            } else if tag.starts_with("w:rFonts ") {
                names.extend(["w:ascii=\"", "w:hAnsi=\"", "w:eastAsia=\"", "w:cs=\""].iter().filter_map(|k| word(k)));
                it.east.extend(word("w:eastAsia=\"").filter(|n| !it.east.contains(n)));
            } else if tag.starts_with("name val=") || tag.starts_with("rFont val=") {
                names.extend(word("val=\""));
                cell.get_or_insert_default().0 = word("val=\"").unwrap_or_default();
            } else if tag.starts_with("family val=") {
                let kind = if word("val=\"").as_deref() == Some("1") { Kind::Roman } else { Kind::Other };
                cell.get_or_insert_default().1.kind = kind;
            } else if tag.starts_with("charset val=") {
                cell.get_or_insert_default().1.charset = word("val=\"").and_then(|n| n.parse().ok());
            } else if tag == "/font" || tag == "/rPr" {
                if let Some(said) = cell.take().filter(|(name, _)| !name.is_empty() && !it.said.iter().any(|(n, _)| n == name)) {
                    it.said.push(said);
                }
            } else if tag.starts_with("m:mathFont ") || tag.starts_with("m:oMath") {
                names.insert("Cambria Math".into());
            } else if tag.starts_with("style:font-face ") {
                // An OpenDocument text's own table.
                if let Some(name) = missing::value(tag, "svg:font-family") {
                    let kind = match missing::value(tag, "style:font-family-generic").as_deref() {
                        Some("roman") => Kind::Roman,
                        Some(_) => Kind::Other,
                        None => Kind::Unsaid,
                    };
                    it.said.push((name.trim_matches('\'').to_string(), Said { kind, ..Default::default() }));
                }
            } else if let Some(name) = word("typeface=\"") {
                // PowerPoint goes by a family's bits only where the pitch's are left empty, and writes the character set as a signed byte.
                let kind = if word("pitchFamily=\"").as_deref() == Some("16") { Kind::Roman } else { Kind::Unsaid };
                let charset = word("charset=\"").and_then(|n| n.parse::<i32>().ok()).filter(|n| (-128..256).contains(n)).map(|n| n as u8);
                if (charset.is_some() || kind != Kind::Unsaid) && !it.said.iter().any(|(n, _)| *n == name) {
                    it.said.push((name.clone(), Said { alt: None, kind, charset }));
                }
                names.insert(name);
            }
        }
    }
    if it.han {
        it.east.extend(scripts.iter().filter(|n| !n.is_empty()).cloned());
        names.extend(scripts);
    }
    it.names = names.into_iter().filter(|n| !n.is_empty() && !n.starts_with('+')).collect();
    it
}

/// What an RTF's table of fonts says of each: its family and its character set, of those with plain names.
fn said_in_rtf(bytes: &[u8]) -> Vec<(String, Said)> {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1 << 20)]);
    let Some((_, table)) = head.split_once("{\\fonttbl") else { return Vec::new() };
    let mut all = Vec::new();
    for font in table.split("{\\f").skip(1) {
        // The table's own end, or the next group of the head.
        let Some((words, rest)) = font.split_once(';') else { break };
        let mut said = Said::default();
        // What is in a group of its own (the other name, the PANOSE number) comes before the name.
        let mut plain = String::new();
        let mut deep = 0;
        for c in words.chars() {
            match c {
                '{' => deep += 1,
                '}' => {
                    deep -= 1;
                    plain.push(' ');
                }
                _ if deep == 0 => plain.push(c),
                _ => {}
            }
        }
        for word in plain.split('\\').skip(1) {
            let word = word.split(' ').next().unwrap_or(word);
            match word {
                "froman" => said.kind = Kind::Roman,
                "fswiss" | "fmodern" | "fscript" | "fdecor" => said.kind = Kind::Other,
                _ => said.charset = word.strip_prefix("fcharset").and_then(|n| n.parse().ok()).or(said.charset),
            }
        }
        if let Some(name) = plain.rsplit('\\').next().and_then(|last| last.split_once(' ')).map(|(_, name)| name.trim()).filter(|n| !n.is_empty() && !plain.contains("\\'")) {
            all.push((name.to_string(), said));
        }
        if rest.trim_start().starts_with("}}") {
            break;
        }
    }
    all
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
    watch(cx);
    crate::font_list::warm(cx);
}

/// The faces the app carries, given to the engines: what a document is laid out in, on whichever thread does it.
pub fn engines_ready() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        let _ = deckcraft_fonts::STAND_IN.set(wordcraft_fonts::word::stand_in);
        let _ = deckcraft_fonts::IN_PLACE.set(on_a_slide);
        missing::set_home(match crate::i18n::lang() {
            "ja" => missing::JAPANESE,
            "ko" => missing::KOREAN,
            "zh-Hant" => missing::TRADITIONAL,
            _ => 0,
        });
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
    // Lent as they lie on the disk: a face read in stays for the life of the app in any case, and each family comes here once.
    let files = waiting.into_iter().map(|file| Cow::Borrowed((**Box::leak(Box::new(file))).as_ref())).collect();
    if let Err(e) = cx.text_system().add_fonts(files) {
        eprintln!("files: Office's own faces did not load: {e}");
    }
    // What stood in for them, and for others by them, is forgotten.
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// The faces of the systems that a cell in one of Office's own is set in, the nearest first.
fn near_in_cells(name: &str) -> &'static [&'static str] {
    match name.to_lowercase().as_str() {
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
        "ms gothic" | "ms pgothic" | "meiryo" | "メイリオ" | "yu gothic" | "游ゴシック" | "yu gothic light" | "游ゴシック light" => &["Hiragino Sans", "Yu Gothic", "Noto Sans CJK JP"],
        "ms mincho" | "ms pmincho" | "yu mincho" | "游明朝" | "yu mincho light" | "游明朝 light" => &["Hiragino Mincho ProN", "Yu Mincho", "Noto Serif CJK JP"],
        _ => &[],
    }
}

/// What a face named in a document is set in, once it has been asked.
static KNOWN: std::sync::LazyLock<Mutex<HashMap<SharedString, Option<SharedString>>>> = std::sync::LazyLock::new(Default::default);

/// The face to set a document's in: its own where the machine has it, else
/// the one drawn to its widths or nearest to it, else what Excel takes for
/// it. None where the window has none of them, and its own is used.
pub fn family(name: &SharedString, window: &Window) -> Option<SharedString> {
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    known
        .entry(name.clone())
        .or_insert_with(|| {
            let has = |f: &str| window.text_system().font_id(&font(f.to_string())).is_ok();
            // One weight of a family, named as Word names it, is that face and not the family's plain one.
            let one = face(name, false, false).filter(|f| !f.is_variable() && !f.family.eq_ignore_ascii_case(name) && f.legacy_family.eq_ignore_ascii_case(name)).and_then(|f| f.postscript_name());
            if let Some(one) = one.filter(|f| has(f)) {
                return Some(one.into());
            }
            if has(name) {
                return Some(name.clone());
            }
            if let Some(open) = wordcraft_fonts::word::stand_in(name).filter(|f| has(f)) {
                return Some(open.into());
            }
            // The window knows a face by its English name, and a workbook may say 等线.
            let own = face(name, false, false).map(|f| f.family.clone()).filter(|f| has(f));
            // What Excel takes for one that is not here, by the name its file has it by or by the window's.
            let put = || Some(in_cells(name)).and_then(|f| if has(&f) { Some(f) } else { face(&f, false, false).map(|f| f.family.clone()).filter(|f| has(f)) });
            own.or_else(|| near_in_cells(name).iter().find(|f| has(f)).map(|f| f.to_string())).or_else(put).map(SharedString::from)
        })
        .clone()
}

/// Whether a letter is one of East Asia, whose face in a cell of a Latin one is lent.
pub(crate) fn east(c: char) -> bool {
    matches!(c, '\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}')
}

/// The faces a cell's Chinese and Korean are set in where its own is a Latin one, for the window: those the paper takes too (`word::lent`).
pub fn behind(window: &Window) -> Option<gpui::FontFallbacks> {
    thread_local!(static KEPT: std::cell::RefCell<Option<(usize, Option<gpui::FontFallbacks>)>> = const { std::cell::RefCell::new(None) });
    KEPT.with_borrow_mut(|kept| {
        let now = arrivals();
        if let Some((_, behind)) = kept.as_ref().filter(|(at, _)| *at == now) {
            return behind.clone();
        }
        let has = |f: &String| window.text_system().font_id(&font(f.clone())).is_ok();
        let names: Vec<String> = [false, true].into_iter().filter_map(|hangul| wordcraft_fonts::word::lent(hangul, false, false)).map(|r| r.face.family.clone()).filter(has).collect();
        let behind = (!names.is_empty()).then(|| gpui::FontFallbacks::from_fonts(names));
        *kept = Some((now, behind.clone()));
        behind
    })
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

    /// Files made of their parts.
    fn made(parts: &[(&str, String)]) -> Vec<u8> {
        use std::io::Write as _;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, text) in parts {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    /// A document with words in faces that are nowhere, its font table saying what they are.
    fn made_document(faces: &[(&str, &str, &str)]) -> Vec<u8> {
        const W: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";
        const TYPES: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.";
        const LINKS: &str = "xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"";
        const KIND: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
        let words: String = faces.iter().map(|(name, _, words)| format!("<w:p><w:r><w:rPr><w:rFonts w:ascii=\"{name}\" w:hAnsi=\"{name}\" w:eastAsia=\"{name}\" w:cs=\"{name}\"/></w:rPr><w:t>{words}</w:t></w:r></w:p>")).collect();
        let table: String = faces.iter().map(|(name, said, _)| format!("<w:font w:name=\"{name}\">{said}</w:font>")).collect();
        made(&[
            ("[Content_Types].xml", format!("<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"{TYPES}document.main+xml\"/><Override PartName=\"/word/fontTable.xml\" ContentType=\"{TYPES}fontTable+xml\"/></Types>")),
            ("_rels/.rels", format!("<Relationships {LINKS}><Relationship Id=\"r1\" Type=\"{KIND}officeDocument\" Target=\"word/document.xml\"/></Relationships>")),
            ("word/_rels/document.xml.rels", format!("<Relationships {LINKS}><Relationship Id=\"r1\" Type=\"{KIND}fontTable\" Target=\"fontTable.xml\"/></Relationships>")),
            ("word/document.xml", format!("<w:document {W}><w:body>{words}</w:body></w:document>")),
            ("word/fontTable.xml", format!("<w:fonts {W}>{table}</w:fonts>")),
        ])
    }

    /// The faces a document does not find here are set as Word sets them, by its font table; and opened, written in and saved it says the same names, and the same of them.
    #[test]
    fn a_missing_face_is_set_by_the_font_table_and_the_table_is_kept() {
        engines_ready();
        let full = "<w:altName w:val=\"Nowhere Either\"/><w:panose1 w:val=\"02020603050405020304\"/><w:charset w:val=\"00\"/><w:family w:val=\"roman\"/><w:pitch w:val=\"variable\"/><w:sig w:usb0=\"E0002AFF\" w:usb1=\"C0007843\" w:usb2=\"00000009\" w:usb3=\"00000000\" w:csb0=\"000001FF\" w:csb1=\"00000000\"/>";
        let faces = [
            ("Folio Made Roman", full, "Hamburg"),
            ("Folio Made Swiss", "<w:charset w:val=\"00\"/><w:family w:val=\"swiss\"/>", "Hamburg"),
            ("Folio Made Other", "<w:altName w:val=\"Cambria\"/><w:family w:val=\"swiss\"/>", "Hamburg"),
            ("Folio Made Song", "<w:charset w:val=\"86\"/><w:family w:val=\"roman\"/>", "永和"),
            ("Folio Made Hei", "<w:charset w:val=\"86\"/><w:family w:val=\"auto\"/>", "永和"),
            ("Folio Made Batang", "<w:charset w:val=\"81\"/><w:family w:val=\"roman\"/>", "한국"),
        ];
        let bytes = made_document(&faces);
        bring(for_pages(&bytes), For::Word);
        let set = |name: &str, bold: bool| wordcraft_fonts::word::resolve(name, bold, false).face.id();
        for (name, office) in [("Folio Made Roman", "Cambria"), ("Folio Made Swiss", "Calibri"), ("Folio Made Other", "Cambria"), ("Folio Made Song", "SimSun"), ("Folio Made Hei", "Microsoft YaHei"), ("Folio Made Batang", "Batang")] {
            for bold in [false, true] {
                assert_eq!(set(name, bold), set(office, bold), "{name}");
            }
            assert_eq!(wordcraft_fonts::word::east_asian_line(name), wordcraft_fonts::word::east_asian_line(office).filter(|_| !wordcraft_fonts::FontDb::global().has_family(office)), "{name}");
            let shown = wordcraft_fonts::word::resolve(office, false, false).face.legacy_family.clone();
            assert!(set_in_for(name, For::Word).unwrap().contains(&shown), "{name}");
        }
        let mut s = wordcraft_engine::Session::new(wordcraft_docx::read(&bytes).unwrap());
        s.run("caret.docEnd", &serde_json::json!({})).unwrap();
        s.run("text.insert", &serde_json::json!({"text": " more"})).unwrap();
        let after = wordcraft_docx::write(&s.doc).unwrap();
        let part = |bytes: &[u8]| {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap().by_name("word/fontTable.xml").unwrap(), &mut text).unwrap();
            text
        };
        assert_eq!(part(&bytes), part(&after));
        let now = named(&after);
        assert!(faces.iter().all(|(name, ..)| now.contains_key(*name)) && !now.contains_key("SimSun"), "{now:?}");
    }

    /// A deck and a workbook say what a face is beside its name, each in its own way, and each is set by its own program's rule.
    #[test]
    fn a_missing_face_of_a_deck_and_a_workbook() {
        engines_ready();
        let slide = r#"<a:latin typeface="Folio Deck Roman" pitchFamily="18" charset="0"/><a:ea typeface="Folio Deck Gothic" panose="020B0604020202020204" pitchFamily="34" charset="-128"/><a:latin typeface="Folio Deck Hei" charset="-122"/>"#;
        bring(named_in(&made(&[("ppt/slides/slide1.xml", slide.into())]), For::Deck), For::Deck);
        assert_eq!(missing::said(By::Deck, "folio deck gothic").and_then(|s| s.charset), Some(missing::JAPANESE));
        let deck = deckcraft_fonts::FontDb::global();
        assert_eq!(deck.face("Folio Deck Roman", "Bold").family, deck.face("Calibri", "Bold").family);
        let near = |office: &str| if deck.has_family(office) { Some(office.to_string()) } else { wordcraft_fonts::word::near(office).find(|f| deck.has_family(f)).map(String::from) };
        assert_eq!(on_a_slide("Folio Deck Gothic", true), near("Yu Gothic"));
        assert_eq!(on_a_slide("Folio Deck Hei", false), near("Microsoft YaHei"));
        assert_eq!(on_a_slide("Folio Deck Nothing Said", true), near("Microsoft YaHei"));

        let styles = r#"<fonts><font><sz val="11"/><name val="Folio Cell Latin"/><family val="2"/><charset val="0"/></font><font><name val="Folio Cell Song"/><family val="3"/><charset val="134"/><scheme val="minor"/></font><font><name val="Verdana Folio"/></font></fonts>"#;
        bring(named_in(&made(&[("xl/styles.xml", styles.into())]), For::Sheet), For::Sheet);
        assert_eq!(in_cells("Folio Cell Latin"), in_cells("Times New Roman"));
        // Where nothing stands in for SimSun, a system with no Chinese face, each keeps its own name.
        let song = anywhere(&in_cells("SimSun"));
        if song {
            assert_eq!(in_cells("Folio Cell Song"), in_cells("SimSun"));
        }
        if anywhere("Verdana") {
            assert_eq!(in_cells("Verdana Folio"), "Verdana");
        }
        assert_eq!(in_cells("Folio Cell Latin"), in_cells("folio cell latin "));
        assert!(!song || set_in_for("Folio Cell Song", For::Sheet).unwrap().contains(&in_cells("SimSun")));
    }

    /// The second face of a file of two is taken out whole.
    #[test]
    fn a_face_is_taken_out_of_its_file() {
        let font = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/probe-one.ttf")).unwrap();
        // The same font twice over, its tables where they lie behind the file's own head.
        let mut two = [b"ttcf".as_slice(), &[0, 1, 0, 0], &2u32.to_be_bytes(), &20u32.to_be_bytes(), &20u32.to_be_bytes()].concat();
        let tables = usize::from(u16::from_be_bytes([font[4], font[5]]));
        let mut moved = font.clone();
        for n in 0..tables {
            let at = 12 + 16 * n + 8;
            let lies = u32::from_be_bytes(font[at..at + 4].try_into().unwrap()) + 20;
            moved[at..at + 4].copy_from_slice(&lies.to_be_bytes());
        }
        two.extend(moved);
        let db = wordcraft_fonts::FontDb::with_font_dirs(Vec::new());
        assert!(db.add_shared(vec![std::sync::Arc::new(alone(&two, 1).unwrap())]) > 0 && db.has_family("Folio Probe One"));
        assert!(alone(&two, 2).is_none() && alone(&font, 0).is_none() && alone(&two[..200], 1).is_none());
    }

    #[test]
    fn an_rtf_says_what_its_faces_are() {
        let rtf = br"{\rtf1\ansi{\fonttbl{\f0\froman\fcharset0\fprq2{\*\panose 02020603050405020304}{\*\falt Nowhere}Folio One;}{\f1\fswiss\fcharset134 Folio Two;}{\f2\fnil Folio Three;}}{\colortbl;\red1\green2\blue3;}{\f0 text; not a face}}";
        let said = |kind, charset| Said { alt: None, kind, charset };
        assert_eq!(said_in_rtf(rtf), [("Folio One".to_string(), said(Kind::Roman, Some(0))), ("Folio Two".to_string(), said(Kind::Other, Some(134))), ("Folio Three".to_string(), said(Kind::Unsaid, None))]);
        assert!(said_in_rtf(b"{\\rtf1 none}").is_empty());
    }

    /// A folder's documents, decks and workbooks as PDFs, read as the panes read them, so the faces in them can be told beside those in Office's own: `FILE_VIEW_DRAW=<folder> FILE_VIEW_MADE=<folder> cargo test -p file-view a_folder_in_its_faces -- --ignored`.
    #[test]
    #[ignore = "wants a folder"]
    fn a_folder_in_its_faces() {
        engines_ready();
        for path in std::fs::read_dir(std::env::var("FILE_VIEW_DRAW").expect("a folder")).unwrap().flatten().map(|e| e.path()) {
            let pdf = match path.extension().and_then(|e| e.to_str()) {
                Some("docx" | "doc" | "rtf" | "odt") => wordcraft_pdf::export(&crate::word::read(&path).unwrap(), &Default::default()).unwrap(),
                Some("pptx") => deckcraft_pdf::export(crate::deck::read(&path).unwrap().shown(), &Default::default()).unwrap(),
                Some("xlsx") => {
                    let crate::sheet::data::Read::Book(book, _) = crate::sheet::data::read(&path, None).unwrap() else { continue };
                    let how = crate::sheet::on_paper::How::of(&book.wb.sheet(0).unwrap().print, "a4");
                    crate::sheet::on_paper::pdf(&book.wb, &how, None, "", &path, &|_, _| true).unwrap()
                }
                _ => continue,
            };
            leave(&path.file_stem().unwrap().to_string_lossy(), "pdf", &pdf);
        }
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
        assert_eq!(named_in(&write(&[("word/theme.xml", theme), ("word/document.xml", &words("a"))]), For::Word), ["Aptos", "Cambria", "SimSun"]);
        assert_eq!(named_in(&write(&[("word/theme.xml", theme), ("word/document.xml", &words("窑"))]), For::Word), ["Aptos", "Cambria", "SimSun", "等线"]);
        assert_eq!(named_in(&write(&[("xl/styles.xml", r#"<font><sz val="11"/><name val="Calibri"/></font>"#)]), For::Sheet), ["Calibri"]);
        assert!(named_in(b"no zip", For::Word).is_empty());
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

    /// Words set in a face as Word sets them: where each line begins, by its page and its place in the words, and how far down the second one is.
    fn breaks(words: &str, family: &str, bold: bool, italic: bool) -> (Vec<(usize, usize)>, f32) {
        let mut s = wordcraft_engine::Session::new(wordcraft_doc::Document::default());
        for (id, with) in [("format.font", serde_json::json!({"name": family})), ("format.bold", serde_json::json!({"on": bold})), ("format.italic", serde_json::json!({"on": italic}))] {
            if id == "format.font" || (id == "format.bold" && bold) || (id == "format.italic" && italic) {
                s.run(id, &with).unwrap();
            }
        }
        s.run("text.insert", &serde_json::json!({"text": words})).unwrap();
        leave(&format!("face {family}"), "docx", &wordcraft_docx::write(&s.doc).unwrap());
        let layout = s.layout();
        let start = s.doc.start_of(wordcraft_doc::StoryRef::Body);
        let (mut breaks, mut was, mut tall) = (Vec::new(), None::<(usize, f32)>, 0.);
        for off in words.char_indices().map(|(at, _)| at) {
            let mut at = start.clone();
            at.off = off;
            let Some(c) = layout.caret_on(&at, 0) else { continue };
            // By where it stands across: two faces on one line have carets of two heights.
            if was.is_none_or(|(page, x)| page != c.page || c.x < x) {
                if breaks.len() == 1 {
                    tall = c.top;
                }
                breaks.push((c.page, off));
            }
            was = Some((c.page, c.x));
        }
        (breaks, tall)
    }

    /// How many lines and pages of a document break elsewhere without Office, for each face a document is likely to be in, in English and in Chinese: paragraphs of plain words, of figures and marks, and of names. Run with Office here, it writes down where they break; run again with `FILE_VIEW_NO_OFFICE`, it compares: `FILE_VIEW_BREAKS=<a file> cargo test -p file-view breaks_elsewhere -- --ignored --nocapture`. `FILE_VIEW_MADE=<a folder>` leaves the documents.
    #[test]
    #[ignore = "wants Office, and to be run twice"]
    fn breaks_elsewhere() {
        let kept = std::env::var("FILE_VIEW_BREAKS").expect("where the breaks are written down");
        engines_ready();
        let english = [
            "The board met in the morning and spoke at length of the year behind them and of the one to come; nobody left early, and the minutes were agreed before noon. A quick brown fox jumps over the lazy dog, and the office on the first floor has five affluent fjords on its wall. ".repeat(3),
            "Revenue rose 12.5% to $4,318,207 (up from $3.8m) in Q3 2026; costs fell by 7/10 of a point, and 1,204 of 1,310 orders [92%] went out within 24 h @ $19.99 each. ".repeat(4),
            "“Why now?” asked Jörg Müller & Zoë, the CFO's deputy: “WAVE, AVATAR, Type, To, Yes…” It was the café's façade, naïve and passé. ".repeat(4),
        ];
        let chinese = [
            "本公司各部门应于月底前提交年度预算报告，逾期不予受理；特殊情况须经主管副总经理书面批准，并报财务部备案。会议决定，自明年起实行新的考勤办法，由人力资源部负责解释。".repeat(3),
            "第三季度营业收入为4,318,207元，同比增长12.5%，成本下降0.7个百分点；其中华东区占38%，华南区占21%（见表2）。".repeat(4),
            "“为什么是现在？”副总经理问道。请各部门在Budget Report中注明Office版本，并抄送Zoë与Jörg。".repeat(4),
        ];
        let faces = ["Arial", "Times New Roman", "Calibri", "Cambria", "Aptos", "Aptos Display", "Segoe UI", "Candara", "Corbel", "Constantia", "Calibri Light", "Consolas", "Garamond", "宋体", "黑体", "楷体", "仿宋", "微软雅黑", "等线", "Yu Gothic", "Yu Mincho", "Meiryo", "MS Mincho"];
        let hidden = std::env::var_os("FILE_VIEW_NO_OFFICE").is_some();
        type Broken = (Vec<Vec<usize>>, usize);
        let mut was: HashMap<String, Broken> = if hidden { serde_json::from_slice(&std::fs::read(&kept).unwrap()).unwrap() } else { HashMap::new() };
        for name in faces {
            let words = if name.is_ascii() && !name.starts_with("Yu") && !name.starts_with("M") { &english } else { &chinese };
            bring([name], For::Word);
            let here = set_in(name).is_none();
            let lines: Vec<Vec<usize>> = words.iter().map(|w| breaks(w, name, false, false).0.into_iter().map(|(_, off)| off).collect()).collect();
            // Some twenty pages of them, one after another.
            let mut s = wordcraft_engine::Session::new(wordcraft_doc::Document::from_text(&vec![words.join("\n"); 24].join("\n")));
            s.run("select.all", &serde_json::json!({})).unwrap();
            s.run("format.font", &serde_json::json!({ "name": name })).unwrap();
            leave(&format!("pages in {name}"), "docx", &wordcraft_docx::write(&s.doc).unwrap());
            let now = (lines, s.layout().pages.len());
            if !hidden {
                if here {
                    was.insert(name.into(), now);
                }
                continue;
            }
            let shown = wordcraft_fonts::word::resolve(name, false, false).face.legacy_family.clone();
            let Some(was) = was.get(name) else {
                println!("{name}\t{shown}\tnot here to compare");
                continue;
            };
            let apart: Vec<String> = was.0.iter().zip(&now.0).map(|(was, now)| format!("{} of {}", was.iter().filter(|l| !now.contains(l)).count(), was.len())).collect();
            println!("{name}\t{shown}\tlines elsewhere: words {}, figures {}, names {}\tpages: {} and {}", apart[0], apart[1], apart[2], was.1, now.1);
        }
        if !hidden {
            std::fs::write(kept, serde_json::to_vec(&was).unwrap()).unwrap();
        }
    }

    /// A face that comes to a folder of fonts is found once it is looked at again, and what stood in for it is let go.
    #[test]
    fn a_face_installed_is_found() {
        let dir = std::env::temp_dir().join(format!("faces-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (word, deck) = (wordcraft_fonts::FontDb::with_font_dirs(vec![dir.clone()]), deckcraft_fonts::FontDb::with_font_dirs(vec![dir.clone()]));
        assert!(!word.look_again() && !deck.look_again(), "nothing has been read yet");
        assert!(!word.has_family("Folio Probe One") && !deck.has_family("Folio Probe One"));
        let before = word.generation();
        std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/probe-one.ttf"), dir.join("one.ttf")).unwrap();
        assert!(!word.has_family("Folio Probe One"));
        assert!(word.look_again() && deck.look_again());
        assert!(word.has_family("Folio Probe One") && deck.has_family("Folio Probe One") && word.generation() > before);
        assert!(!word.look_again(), "it is as it was");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Something can be fetched only for a face that has something to be fetched.
    #[test]
    fn a_stand_in_that_can_be_fetched() {
        if file_core::look_alikes::folder().is_none() {
            assert!(fetched("Candara") && fetched(" segoe ui ") && !fetched("微软雅黑") && !fetched("Calibri"));
        }
        assert!(!fetched("") && !fetched("等线 Light"));
    }

    /// Every one of the table is another family's name, and none of ours is offered as a face to write in.
    #[test]
    fn the_stand_ins_are_apart_from_what_they_stand_for() {
        for (theirs, ours) in wordcraft_fonts::word::STAND_INS {
            assert_eq!(wordcraft_fonts::word::stand_in(&theirs.to_uppercase()), Some(ours));
            assert!(stands_in(ours) && !stands_in(theirs), "{theirs}");
        }
    }

    /// Caladea is the one drawn to Cambria's widths. Google Fonts has another of the same name whose letters are narrower.
    #[test]
    fn caladea_is_the_one_with_the_widths() {
        engines_ready();
        let face = wordcraft_fonts::FontDb::global().face("Caladea", "Regular");
        let wide = |c: char| (face.advance(face.glyph_for(c)) / face.upem * 1000.).round();
        assert_eq!([' ', 'a', 'b', 'o', 'T'].map(wide), [220., 488., 547., 531., 593.]);
        let styles = wordcraft_fonts::FontDb::global().styles("Caladea");
        assert!(["Regular", "Bold", "Italic", "Bold Italic"].iter().all(|s| styles.iter().any(|o| o == s)), "{styles:?}");
    }

    /// A name whose face is not here is measured with the face that stands in for it, so a line breaks by the stand-in's widths and by no third face's.
    #[test]
    fn a_name_is_measured_by_what_stands_in_for_it() {
        engines_ready();
        let db = wordcraft_fonts::FontDb::global();
        for (theirs, ours) in [("Calibri", "Carlito"), ("Cambria", "Caladea")] {
            for (bold, italic, style) in [(false, false, "Regular"), (true, false, "Bold"), (false, true, "Italic"), (true, true, "Bold Italic")] {
                let set = wordcraft_fonts::word::resolve(theirs, bold, italic);
                // Not where Office's own was read in by another test, or is installed.
                if !set.substituted {
                    continue;
                }
                assert_eq!((set.face.legacy_family.as_str(), set.synth_bold, set.synth_italic), (ours, false, false), "{theirs} {style}");
                let own = db.face(ours, style);
                assert!((' '..='~').all(|c| set.face.advance(set.face.glyph_for(c)) == own.advance(own.glyph_for(c))));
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
        let lines = |family: &str, bold: bool, italic: bool| breaks(&words, family, bold, italic);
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
