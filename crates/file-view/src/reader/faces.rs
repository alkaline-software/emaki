//! The faces a PDF names and does not carry. The fourteen every reader has
//! are the engine's own; a Chinese, Japanese or Korean face not in the file
//! is the system's for that language, found by its file the first time one
//! is asked for.

use std::sync::{Arc, OnceLock};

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
    list.iter().chain(ANY).find_map(|path| {
        let file = std::fs::File::open(path).ok()?;
        // SAFETY: a face of the system's, which nothing writes while the app runs.
        let map = unsafe { memmap2::Mmap::map(&file).ok()? };
        Some(Arc::new(Face(map)) as FontData)
    })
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
