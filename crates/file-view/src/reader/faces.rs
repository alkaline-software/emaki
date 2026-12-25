//! The faces a PDF names and does not carry. The fourteen every reader has
//! are the engine's own; a Chinese, Japanese or Korean face not in the file
//! is the system's for that language, found by its file the first time one
//! is asked for.

use std::sync::{Arc, Mutex, OnceLock};

use file_core::pdf_marks::FaceFile;
use hayro::hayro_interpret::font::{FontData, FontQuery};
use hayro::hayro_interpret::hayro_cmap::CidFamily;
use hayro::hayro_interpret::InterpreterSettings;

/// Each language's faces by their files, on a Mac, on Windows and on Linux:
/// the first that is there.
const HANS: &[&str] = &["/System/Library/Fonts/Hiragino Sans GB.ttc", "/System/Library/Fonts/STHeiti Light.ttc", "/System/Library/Fonts/Supplemental/Songti.ttc", "C:\\Windows\\Fonts\\msyh.ttc", "C:\\Windows\\Fonts\\simsun.ttc"];
const HANT: &[&str] = &["/System/Library/Fonts/Supplemental/Songti.ttc", "/System/Library/Fonts/STHeiti Light.ttc", "C:\\Windows\\Fonts\\msjh.ttc", "C:\\Windows\\Fonts\\mingliu.ttc"];
const JA: &[&str] = &["/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc", "/System/Library/Fonts/Hiragino Sans GB.ttc", "C:\\Windows\\Fonts\\YuGothR.ttc", "C:\\Windows\\Fonts\\msgothic.ttc"];
const KO: &[&str] = &["/System/Library/Fonts/AppleSDGothicNeo.ttc", "C:\\Windows\\Fonts\\malgun.ttf"];
const ANY: &[&str] = &["/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc", "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf"];

struct Face(memmap2::Mmap);

impl AsRef<[u8]> for Face {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

fn found(list: &[&str]) -> Option<FontData> {
    list.iter().chain(ANY).find_map(|path| found_at(path))
}

fn found_at(path: &str) -> Option<FontData> {
    let file = std::fs::File::open(path).ok()?;
    // SAFETY: a face of the system's, which nothing writes while the app runs.
    let map = unsafe { memmap2::Mmap::map(&file).ok()? };
    Some(Arc::new(Face(map)) as FontData)
}

fn face(family: &CidFamily) -> Option<(FontData, u32)> {
    static KEPT: [OnceLock<Option<FontData>>; 4] = [const { OnceLock::new() }; 4];
    let (slot, list) = match family {
        CidFamily::AdobeGB1 => (0, HANS),
        CidFamily::AdobeCNS1 => (1, HANT),
        CidFamily::AdobeJapan1 => (2, JA),
        CidFamily::AdobeKorea1 => (3, KO),
        _ => return None,
    };
    KEPT[slot].get_or_init(|| found(list)).clone().map(|data| (data, 0))
}

/// The scripts a face of the west has besides the letters every reader does:
/// Cyrillic, Greek, Vietnamese, Arabic, Hebrew, Thai and signs.
const REST: &[&str] = &["/System/Library/Fonts/Supplemental/Arial Unicode.ttf", "/System/Library/Fonts/Helvetica.ttc", "/System/Library/Fonts/Apple Symbols.ttf", "C:\\Windows\\Fonts\\segoeui.ttf", "C:\\Windows\\Fonts\\seguisym.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/usr/share/fonts/dejavu/DejaVuSans.ttf"];

/// The system's faces with a letter in them, for words typed on a page, which
/// the file then carries: the first that has it, those of the language the
/// app is in before the other three of Asia.
pub(super) fn holding(c: char, _bold: bool) -> Option<FaceFile> {
    static READ: Mutex<Vec<(&str, Option<FontData>)>> = Mutex::new(Vec::new());
    let first = match (c as u32, crate::i18n::lang()) {
        (0x3040..=0x30FF | 0x31F0..=0x31FF, _) | (_, "ja") => [JA, HANS, HANT, KO],
        (0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF, _) | (_, "ko") => [KO, HANS, JA, HANT],
        (_, "zh-Hant") => [HANT, HANS, JA, KO],
        _ => [HANS, HANT, JA, KO],
    };
    let asia = matches!(c as u32, 0x1100..=0x11FF | 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF);
    let all = first.into_iter().flatten().chain(ANY);
    let order: Vec<&'static str> = if asia { all.chain(REST).copied().collect() } else { REST.iter().chain(all).copied().collect() };
    let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
    order.into_iter().find_map(|path| {
        if !read.iter().any(|(p, _)| *p == path) {
            read.push((path, found_at(path)));
        }
        let data = read.iter().find(|(p, _)| *p == path)?.1.clone()?;
        Some(FaceFile { key: path.into(), data, index: 0 }).filter(|face| face.has(c))
    })
}

/// What a page is read and drawn with.
pub(crate) fn settings() -> InterpreterSettings {
    static KEPT: OnceLock<InterpreterSettings> = OnceLock::new();
    KEPT.get_or_init(|| {
        let own = InterpreterSettings::default();
        let first = own.font_resolver.clone();
        InterpreterSettings {
            font_resolver: Arc::new(move |query| {
                let cjk = match query {
                    FontQuery::Fallback(f) => f.character_collection.as_ref().and_then(|c| face(&c.family)),
                    FontQuery::Standard(_) => None,
                };
                cjk.or_else(|| first(query))
            }),
            ..own
        }
    })
    .clone()
}
