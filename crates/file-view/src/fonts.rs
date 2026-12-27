//! What a file is set in: its words' face with the faces behind it, as the
//! product says (`set`), the smaller cut of the face for code, for code
//! among words, and the math's. Which faces a person may choose from, and
//! where they come from, is the product's.

use std::borrow::Cow;

use gpui::{App, Global, SharedString};

/// The words' face, and those behind it for what it lacks.
#[derive(Clone, Default)]
struct Faces {
    words: SharedString,
    behind: Option<gpui::FontFallbacks>,
}

impl Global for Faces {}

/// The faces a file's words are set in from now on: at the start, once the
/// product's faces are loaded, and at every change of them. The face for
/// code is the theme's.
pub fn set(words: impl Into<SharedString>, behind: gpui::FontFallbacks, cx: &mut App) {
    cx.set_global(Faces { words: words.into(), behind: Some(behind) });
}

/// The math face's family, as its file names it.
pub fn math_family() -> SharedString {
    "NewComputerModern Math".into()
}

/// The family a document's words are set in: the window's own until one is
/// said.
pub fn words_family(cx: &App) -> SharedString {
    use gpui_component::ActiveTheme as _;
    cx.try_global::<Faces>().map(|f| f.words.clone()).unwrap_or_else(|| cx.theme().font_family.clone())
}

/// The faces behind the words' for what it lacks, Chinese, Japanese and
/// Korean first in the face chosen for them.
pub fn behind_words(cx: &App) -> gpui::FontFallbacks {
    cx.try_global::<Faces>().and_then(|f| f.behind.clone()).unwrap_or_else(|| gpui::FontFallbacks::from_fonts(Vec::new()))
}

/// Setting an element in the words' face with its faces behind it: what
/// every place that names that face does, never `font_family` alone, or
/// its Chinese is the system's sans under a serif.
pub trait Faced: gpui::Styled + Sized {
    fn faced(mut self, family: impl Into<SharedString>, cx: &App) -> Self {
        let fallbacks = behind_words(cx);
        let style = self.text_style();
        style.font_family = Some(family.into());
        style.font_fallbacks = Some(fallbacks);
        self
    }
}

impl<T: gpui::Styled> Faced for T {}

/// How large a block of code in a file is set beside the file's words.
pub fn code_px(words_px: f32) -> f32 {
    (words_px * INLINE_SCALE).round()
}

/// What gets the code's face ready on another thread: how its letters are measured is found out once for a face and a size, 40 ms of the frame that showed the first code file.
pub(crate) struct Shaper {
    text: std::sync::Arc<gpui::TextSystem>,
    font: gpui::Font,
    size: gpui::Pixels,
}

/// The face set last by a `Shaper`.
static SET: std::sync::Mutex<Option<SharedString>> = std::sync::Mutex::new(None);

impl Shaper {
    /// None where that face has been set already.
    pub(crate) fn of(size: f32, cx: &App) -> Option<Self> {
        use gpui_component::ActiveTheme as _;
        let family = cx.theme().mono_font_family.clone();
        let set = SET.lock().unwrap_or_else(|e| e.into_inner()).as_ref() == Some(&family);
        (!set).then(|| Shaper { text: cx.text_system().clone(), font: gpui::font(family), size: gpui::px(size) })
    }

    /// The face, and the first lines of a text, a screen of them.
    pub(crate) fn set(&self, words: &str) {
        *SET.lock().unwrap_or_else(|e| e.into_inner()) = Some(self.font.family.clone());
        gpui_base::input::prepare_monospace(&self.text, &self.font, self.size);
        let text = gpui::WindowTextSystem::new(self.text.clone());
        for line in words.lines().filter(|l| l.len() < 400).take(50) {
            let run = gpui::TextRun { len: line.len(), font: self.font.clone(), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
            text.layout_line(line, self.size, &[run], None);
        }
    }
}

/// The monospace family code among words is set in: the smaller cut of the
/// one in use, or that one where no cut of it could be made.
pub fn inline_mono_family(cx: &App) -> SharedString {
    use gpui_component::ActiveTheme as _;
    let family = &cx.theme().mono_font_family;
    inline_family(family).unwrap_or_else(|| family.clone())
}

/// A face's file mapped and never let go: the text system reads it in
/// place, as it reads a carried face, and the system pages in what is
/// drawn. Nothing writes over a fetched face's file (`faces::fetch`).
pub fn map(path: &std::path::Path) -> Option<&'static [u8]> {
    let file = std::fs::File::open(path).ok()?;
    // SAFETY: the file is the product's own and is never written or truncated
    // once it is in its folder; a pack fetched again is a new folder.
    let mapped = unsafe { memmap2::Mmap::map(&file) }.ok()?;
    Some(&Box::leak(Box::new(mapped))[..])
}

/// Whether a character is Chinese, Japanese or Korean writing, set in
/// the CJK face: Han in every block, kana, Hangul, Bopomofo, and the
/// punctuation, symbols and full-width forms made for them. Quotes and
/// dashes the scripts share stay in the English face.
pub fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x11FF | 0x2E80..=0x2FDF | 0x2FF0..=0x303F | 0x3040..=0x33FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF
        | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
}

// -- code among words: a smaller, lighter cut of the mono face ------------

/// How large code set among words is beside them: the words' size is an anchor, and the code stands a little under it. A monospace face is drawn large on its body, and on its plate it looked larger still: at the words' own size it stood over them.
pub const INLINE_SCALE: f32 = 0.9;

/// How much lighter code among words is than the words around it, in the weights' hundreds: a monospace letter is wider than a word's, and at the same weight it read as heavier.
const INLINE_LIGHTER: u16 = 100;

/// What the smaller cut of a monospace family is called after its name.
pub const INLINE_SUFFIX: &str = " Inline";

/// The cuts made so far, by their family's name.
static INLINE: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// The family code among words is set in for the mono family `family`: its smaller cut once made (`cut_mono`), else none, and the code is set in the family itself.
pub fn inline_family(family: &str) -> Option<SharedString> {
    let name = format!("{family}{INLINE_SUFFIX}");
    INLINE.lock().unwrap_or_else(|p| p.into_inner()).iter().any(|n| *n == name).then(|| name.into())
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// The tables of the face whose directory starts at `dir`, by tag.
fn tables_at(font: &[u8], dir: usize) -> Option<Vec<([u8; 4], Vec<u8>)>> {
    let count = u16_at(font, dir + 4)? as usize;
    let mut tables = Vec::with_capacity(count);
    for ix in 0..count {
        let rec = dir + 12 + ix * 16;
        let tag: [u8; 4] = font.get(rec..rec + 4)?.try_into().ok()?;
        let (at, len) = (u32_at(font, rec + 8)? as usize, u32_at(font, rec + 12)? as usize);
        tables.push((tag, font.get(at..at.checked_add(len)?)?.to_vec()));
    }
    Some(tables)
}

/// A font file of one face made of `tables`, under the header `head` (a face's first twelve bytes), each table's sum and the file's set as a font file must have them.
pub fn font_of(head: &[u8], tables: &mut [([u8; 4], Vec<u8>)]) -> Option<Vec<u8>> {
    let sum = |data: &[u8]| {
        data.chunks(4).fold(0u32, |sum, chunk| {
            let mut word = [0u8; 4];
            word[..chunk.len()].copy_from_slice(chunk);
            sum.wrapping_add(u32::from_be_bytes(word))
        })
    };
    for (tag, data) in tables.iter_mut() {
        if tag == b"head" {
            // The file's own sum, set once the file is whole.
            data.get_mut(8..12)?.copy_from_slice(&[0; 4]);
        }
    }
    let mut out = head.get(..12)?.to_vec();
    let mut body = Vec::new();
    let mut head_at = None;
    for (tag, data) in tables.iter() {
        let at = 12 + tables.len() * 16 + body.len();
        if tag == b"head" {
            head_at = Some(at);
        }
        out.extend_from_slice(tag);
        out.extend_from_slice(&sum(data).to_be_bytes());
        out.extend_from_slice(&(at as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        body.extend_from_slice(data);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    out.extend_from_slice(&body);
    let adjust = 0xB1B0_AFBAu32.wrapping_sub(sum(&out));
    let head_at = head_at?;
    out.get_mut(head_at + 8..head_at + 12)?.copy_from_slice(&adjust.to_be_bytes());
    Some(out)
}

/// `word` set into a face's name before its style's part (`Font-Bold`), or after it where it has none.
pub fn tight_before_style(text: &str, word: &str) -> String {
    match text.find('-') {
        Some(at) => format!("{}{word}{}", &text[..at], &text[at..]),
        None => format!("{text}{word}"),
    }
}

/// A `name` table with the names `edit` gives in place of theirs: it gets each record's id and text, and answers with a new text or None to keep it.
fn renamed(name: &[u8], edit: impl Fn(u16, &str) -> Option<String>) -> Option<Vec<u8>> {
    let (count, strings) = (u16_at(name, 2)? as usize, u16_at(name, 4)? as usize);
    let mut records = Vec::with_capacity(count);
    let mut storage: Vec<u8> = Vec::new();
    for ix in 0..count {
        let rec = 6 + ix * 12;
        let (platform, id) = (u16_at(name, rec)?, u16_at(name, rec + 6)?);
        let (len, at) = (u16_at(name, rec + 8)? as usize, strings + u16_at(name, rec + 10)? as usize);
        let raw = name.get(at..at + len)?;
        // Unicode and Windows names are UTF-16, a Mac's one byte a letter.
        let wide = platform != 1;
        let text: String = if wide { String::from_utf16_lossy(&raw.chunks_exact(2).map(|b| u16::from_be_bytes([b[0], b[1]])).collect::<Vec<_>>()) } else { raw.iter().map(|b| *b as char).collect() };
        let text = edit(id, &text).unwrap_or(text);
        let bytes: Vec<u8> = if wide { text.encode_utf16().flat_map(|u| u.to_be_bytes()).collect() } else { text.chars().map(|c| if (c as u32) < 256 { c as u8 } else { b'?' }).collect() };
        records.push((name.get(rec..rec + 8)?.to_vec(), bytes.len() as u16, storage.len() as u16));
        storage.extend_from_slice(&bytes);
    }
    // Format 0: the language tags of format 1 are not carried over.
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&(count as u16).to_be_bytes());
    out.extend_from_slice(&((6 + count * 12) as u16).to_be_bytes());
    for (head, len, at) in records {
        out.extend_from_slice(&head);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&at.to_be_bytes());
    }
    out.extend_from_slice(&storage);
    Some(out)
}

/// A font file again as a face of `family`, drawn `scale` times as large at any size and `INLINE_LIGHTER` lighter: what `size-adjust` does to a face in a style sheet, and a step down its weights. A paragraph is laid out at one size, so code among words can be smaller only by being another face.
///
/// The size is the file's own word: its glyphs are in units, and `unitsPerEm` in `head` says how many make the size asked for. More units to the em and everything in the file is that much smaller, advances and line metrics with the outlines. The weight is the one `OS/2` names, raised a step, so a family's light face is the cut's regular and its regular the cut's medium: asked for at the words' weight, the cut answers with the face a step under it. None for a file that is not a TrueType font read whole.
fn inline_cut(font: &[u8], scale: f32, family: &str) -> Option<Vec<u8>> {
    if !matches!(u32_at(font, 0)?, 0x0001_0000 | 0x7472_7565) {
        return None;
    }
    let mut tables = tables_at(font, 0)?;
    let tight = INLINE_SUFFIX.replace(' ', "");
    for (tag, data) in tables.iter_mut() {
        match &*tag {
            b"head" => {
                let units = (u16_at(data, 18)? as f32 / scale).round().clamp(16., 16384.) as u16;
                data.get_mut(18..20)?.copy_from_slice(&units.to_be_bytes());
            }
            b"OS/2" => {
                let weight = (u16_at(data, 4)? + INLINE_LIGHTER).min(1000);
                data.get_mut(4..6)?.copy_from_slice(&weight.to_be_bytes());
            }
            b"name" => {
                *data = renamed(data, |id, text| match id {
                    // The family, the typographic family, the WWS family.
                    1 | 16 | 21 => Some(family.to_string()),
                    // The full, PostScript and unique names, and a variable
                    // font's prefix: before the style's part where there is
                    // one, so no two faces of the window share one.
                    3 | 4 | 6 | 25 => Some(tight_before_style(text, &tight)),
                    _ => None,
                })?
            }
            _ => {}
        }
    }
    font_of(font.get(..12)?, &mut tables)
}

/// One table of the face whose directory starts at `dir`, where it lies in the file.
fn table_in<'a>(font: &'a [u8], dir: usize, tag: &[u8; 4]) -> Option<&'a [u8]> {
    let count = u16_at(font, dir + 4)? as usize;
    let rec = (0..count).map(|ix| dir + 12 + ix * 16).find(|&rec| font.get(rec..rec + 4) == Some(&tag[..]))?;
    let (at, len) = (u32_at(font, rec + 8)? as usize, u32_at(font, rec + 12)? as usize);
    font.get(at..at.checked_add(len)?)
}

/// The family a carried face's file says it is, read where the file lies: a face of Chinese is 8 to 26 MB, and the family is asked of every face carried.
pub fn family_of(font: &[u8]) -> Option<String> {
    let name = table_in(font, 0, b"name")?;
    name_of(name, 16, &[0x409]).or_else(|| name_of(name, 1, &[0x409]))
}

/// The smaller cut of the monospace family in use (`inline_cut`), for code among words, made once and only for the family the note sets code in: every face of a carried family, or the system's face of it from its file. A face whose file is not a TrueType font read whole (a collection, a CFF face) has none, and code among words is set in the face itself at the words' size.
pub fn cut_mono(family: &str, carried: &[&'static [u8]], cx: &mut App) {
    let name = format!("{family}{INLINE_SUFFIX}");
    if family.is_empty() || inline_family(family).is_some() {
        return;
    }
    let made: Vec<Cow<'static, [u8]>> = carried.iter().filter(|font| family_of(font).as_deref() == Some(family)).filter_map(|font| inline_cut(font, INLINE_SCALE, &name)).map(Cow::Owned).collect();
    let ours = !made.is_empty();
    let cuts = if made.is_empty() {
        let Some(cut) = system_font_file(family).and_then(|bytes| inline_cut(&bytes, INLINE_SCALE, &name)) else { return };
        vec![Cow::Owned(cut)]
    } else {
        made
    };
    // Whether the system took a cut of a face of its own is asked of the
    // list of every font there is, a tenth of a second of a launch; one of
    // a carried face always is taken.
    if cx.text_system().add_fonts(cuts).is_ok() && (ours || cx.text_system().all_font_names().contains(&name)) {
        INLINE.lock().unwrap_or_else(|p| p.into_inner()).push(name);
    }
}

/// The file a face of the system's regular cut is in.
#[cfg(target_os = "macos")]
fn system_font_file(family: &str) -> Option<Vec<u8>> {
    use core_text::font_descriptor::TraitAccessors as _;
    let found = std::panic::catch_unwind(|| {
        let faces = core_text::font_collection::create_for_family(family)?.get_descriptors()?;
        let paths: Vec<std::path::PathBuf> = faces.iter().filter_map(|d| d.font_path()).collect();
        // The upright one at the regular weight, where the family says.
        faces.iter().find(|d| d.traits().symbolic_traits() & (core_text::font_descriptor::kCTFontBoldTrait | core_text::font_descriptor::kCTFontItalicTrait) == 0).and_then(|d| d.font_path()).or_else(|| paths.first().cloned())
    });
    std::fs::read(found.ok().flatten()?).ok()
}

#[cfg(not(target_os = "macos"))]
fn system_font_file(_: &str) -> Option<Vec<u8>> {
    None
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    data.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]))
}

/// A name of a `name` table by its id, in the first of `langs` it has.
pub fn name_of(name: &[u8], id: u16, langs: &[u16]) -> Option<String> {
    let (count, strings) = (u16_at(name, 2)? as usize, u16_at(name, 4)? as usize);
    let mut found: Vec<(usize, String)> = Vec::new();
    for ix in 0..count {
        let rec = 6 + ix * 12;
        let (platform, lang, nid) = (u16_at(name, rec)?, u16_at(name, rec + 4)?, u16_at(name, rec + 6)?);
        if nid != id || platform == 1 {
            continue;
        }
        let (len, at) = (u16_at(name, rec + 8)? as usize, strings + u16_at(name, rec + 10)? as usize);
        let Some(raw) = name.get(at..at + len) else { continue };
        let text = String::from_utf16_lossy(&raw.chunks_exact(2).map(|b| u16::from_be_bytes([b[0], b[1]])).collect::<Vec<_>>());
        found.push((langs.iter().position(|l| *l == lang).unwrap_or(langs.len()), text));
    }
    found.into_iter().min_by_key(|(rank, _)| *rank).map(|(_, text)| text)
}

/// A face held as bytes made known to the system's text layout for as
/// long as the app runs: gpui hands its own faces to Core Text unnamed,
/// and a run's fallbacks are found by name among the faces Core Text
/// knows, so a carried face was never one where it was not also
/// installed.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn register_with_system(bytes: &'static [u8]) {
    use std::ffi::c_void;
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGDataProviderCreateWithData(info: *mut c_void, data: *const c_void, size: usize, release: *const c_void) -> *mut c_void;
        fn CGDataProviderRelease(provider: *mut c_void);
        fn CGFontCreateWithDataProvider(provider: *mut c_void) -> *mut c_void;
        fn CGFontRelease(font: *mut c_void);
    }
    #[link(name = "CoreText", kind = "framework")]
    extern "C" {
        fn CTFontManagerRegisterGraphicsFont(font: *mut c_void, error: *mut *mut c_void) -> bool;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(obj: *mut c_void);
    }
    // SAFETY: the bytes live as long as the app; each object made here is
    // released once, and an error is released where one is given.
    unsafe {
        let provider = CGDataProviderCreateWithData(std::ptr::null_mut(), bytes.as_ptr().cast(), bytes.len(), std::ptr::null());
        if provider.is_null() {
            return;
        }
        let font = CGFontCreateWithDataProvider(provider);
        CGDataProviderRelease(provider);
        if font.is_null() {
            return;
        }
        let mut error: *mut c_void = std::ptr::null_mut();
        // False where the system already has a face of that name, which
        // is then the one found.
        let _ = CTFontManagerRegisterGraphicsFont(font, &mut error);
        if !error.is_null() {
            CFRelease(error);
        }
        CGFontRelease(font);
    }
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub fn register_with_system(_: &'static [u8]) {}

#[cfg(test)]
mod tests {
    /// A cut is the face drawn smaller and a step lighter, under its own family's name.
    #[test]
    fn a_cut_is_smaller_lighter_and_named_apart() {
        let font = include_bytes!("../assets/fonts/Carlito-Regular.ttf");
        let cut = super::inline_cut(font, super::INLINE_SCALE, "Carlito Inline").expect("a TrueType face");
        let table = |f: &[u8], tag: &[u8; 4]| super::table_in(f, 0, tag).unwrap().to_vec();
        let units = |f: &[u8]| super::u16_at(&table(f, b"head"), 18).unwrap() as f32;
        let weight = |f: &[u8]| super::u16_at(&table(f, b"OS/2"), 4).unwrap();
        assert_eq!(units(&cut), (units(font) / super::INLINE_SCALE).round());
        assert_eq!(weight(&cut), weight(font) + 100);
        assert_eq!(super::family_of(&cut).as_deref(), Some("Carlito Inline"));
    }

    /// Two faces of one PostScript name, their glyphs numbered otherwise,
    /// as two versions of a font on one Mac are. A character the text
    /// system takes from the second is drawn from the second: known by its
    /// name alone it was drawn from the first by the second's number, and
    /// `！`, `：` and `？` came out as other marks.
    #[cfg(target_os = "macos")]
    #[test]
    fn two_faces_of_one_name_are_not_one_font() {
        use gpui::{font, px, FontFallbacks, FontRun, PlatformTextSystem as _};
        const ONE: &[u8] = include_bytes!("../tests/files/probe-one.ttf");
        const TWO: &[u8] = include_bytes!("../tests/files/probe-two.ttf");
        let text = gpui_platform_apple::AppleTextSystem::new();
        text.add_fonts(vec![std::borrow::Cow::Borrowed(ONE), std::borrow::Cow::Borrowed(TWO)]).unwrap();
        super::register_with_system(TWO);
        let one = text.font_id(&gpui::Font { fallbacks: Some(FontFallbacks::from_fonts(vec!["Folio Probe Two".into()])), ..font("Folio Probe One") }).unwrap();
        let two = text.font_id(&font("Folio Probe Two")).unwrap();
        // The first is the one its name was last seen on, as a face shown
        // by itself in Settings is.
        let one_again = text.font_id(&font("Folio Probe One")).unwrap();
        assert_ne!(one_again, two);
        let words = "a！：？";
        let line = text.layout_line(words, px(16.), &[FontRun { len: words.len(), font_id: one }]);
        let mut seen = 0;
        for run in &line.runs {
            for g in &run.glyphs {
                let c = words[g.index..].chars().next().unwrap();
                assert_eq!(text.glyph_for_char(run.font_id, c), Some(g.id), "{c} is drawn from the face it was found in");
                seen += 1;
            }
        }
        assert_eq!(seen, 4);
    }
}
