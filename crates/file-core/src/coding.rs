//! How a text file's words are written on the disk. A file that is not
//! UTF-8 is read into it, edited, and written back as it was: UTF-16 by
//! its mark, UTF-8 with a mark, and for the rest what its bytes read best
//! as: Shift JIS by its kana, Big5 and EUC-KR by their commonest
//! characters, GB18030 (which GBK and GB2312 are part of), or Windows'
//! Western code page. Its line breaks are read the same way: a file that
//! writes every one of them `\r\n`, or `\r`, is edited with plain ones and
//! written back with its own.

/// How a file writes its line breaks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ends {
    /// `\n`, or several ways in one file, which the text then keeps.
    #[default]
    Kept,
    CrLf,
    Cr,
}

/// A file's way of writing: its encoding, whether it begins with its mark,
/// and its line breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coding {
    encoding: &'static encoding_rs::Encoding,
    mark: bool,
    ends: Ends,
}

impl Default for Coding {
    fn default() -> Self {
        Self { encoding: encoding_rs::UTF_8, mark: false, ends: Ends::Kept }
    }
}

/// The encodings a person chooses from, by the names they go by, and whether
/// the file begins with its mark.
const CHOICES: [(&str, &encoding_rs::Encoding, bool); 13] = [
    ("UTF-8", encoding_rs::UTF_8, false),
    ("UTF-8 BOM", encoding_rs::UTF_8, true),
    ("UTF-16 LE", encoding_rs::UTF_16LE, true),
    ("UTF-16 BE", encoding_rs::UTF_16BE, true),
    ("GB18030", encoding_rs::GB18030, false),
    ("Big5", encoding_rs::BIG5, false),
    ("Shift JIS", encoding_rs::SHIFT_JIS, false),
    ("EUC-JP", encoding_rs::EUC_JP, false),
    ("EUC-KR", encoding_rs::EUC_KR, false),
    ("Windows-1252", encoding_rs::WINDOWS_1252, false),
    ("Windows-1250", encoding_rs::WINDOWS_1250, false),
    ("Windows-1251", encoding_rs::WINDOWS_1251, false),
    ("KOI8-R", encoding_rs::KOI8_R, false),
];

/// Their names, in the order they are offered in.
pub fn choices() -> impl Iterator<Item = &'static str> {
    CHOICES.iter().map(|(name, ..)| *name)
}

impl Coding {
    pub fn name(&self) -> &'static str {
        self.encoding.name()
    }

    /// The name it is offered by (`choices`), or its own.
    pub fn choice(&self) -> &'static str {
        CHOICES.iter().find(|(_, encoding, mark)| *encoding == self.encoding && *mark == self.mark).map_or(self.encoding.name(), |(name, ..)| name)
    }

    /// The same line breaks in another encoding, by the name it is offered by.
    pub fn in_encoding(self, choice: &str) -> Option<Self> {
        CHOICES.iter().find(|(name, ..)| *name == choice).map(|(_, encoding, mark)| Self { encoding, mark: *mark, ..self })
    }

    /// The same encoding with other line breaks.
    pub fn in_ends(self, ends: Ends) -> Self {
        Self { ends, ..self }
    }

    /// Whether the encoding has every character of a text.
    pub fn has_all(&self, text: &str) -> bool {
        [encoding_rs::UTF_8, encoding_rs::UTF_16LE, encoding_rs::UTF_16BE].contains(&self.encoding) || !self.encoding.encode(text).2
    }

    /// The bytes of a file read in this encoding whatever they look like, a
    /// mark at their head left out. What is no character of it is a
    /// replacement mark, and told of: such a text written back would lose it.
    pub fn read(&self, bytes: &[u8]) -> (Self, String, bool) {
        let mark = match encoding_rs::Encoding::for_bom(bytes) {
            Some((encoding, len)) if encoding == self.encoding => len,
            _ => 0,
        };
        let (text, bad) = self.encoding.decode_without_bom_handling(&bytes[mark..]);
        let (coding, text) = Self { mark: mark > 0, ends: Ends::Kept, ..*self }.with_plain_ends(text.into_owned());
        (coding, text, bad)
    }

    pub fn is_plain(&self) -> bool {
        self.encoding == encoding_rs::UTF_8 && !self.mark
    }

    pub fn ends(&self) -> Ends {
        self.ends
    }

    /// This way of writing, and `text`, which it was read as, with plain
    /// line breaks where every break in it is written one other way.
    pub fn with_plain_ends(self, text: String) -> (Self, String) {
        let ends = ends_of(&text);
        let text = match ends {
            Ends::Kept => text,
            Ends::CrLf => text.replace("\r\n", "\n"),
            Ends::Cr => text.replace('\r', "\n"),
        };
        (Self { ends, ..self }, text)
    }

    /// `text` as the editors of this file hold it: what was typed in it by an
    /// earlier version, which kept the file's own breaks, among them.
    pub fn plain_text(&self, text: &str) -> String {
        match self.ends {
            Ends::Kept => text.to_string(),
            _ => plain_ends(text).into_owned(),
        }
    }

    /// `text` as this file writes it. What the encoding has no character
    /// for makes the file UTF-8: nothing typed is lost to a question mark.
    pub fn encode(&self, text: &str) -> Vec<u8> {
        self.write(text).0
    }

    /// `encode`, and the way it was written in the end.
    pub fn write(&self, text: &str) -> (Vec<u8>, Self) {
        let ended;
        let text = match self.ends {
            Ends::Kept => text,
            ends => {
                ended = plain_ends(text).replace('\n', if ends == Ends::CrLf { "\r\n" } else { "\r" });
                &ended
            }
        };
        if self.encoding == encoding_rs::UTF_16LE || self.encoding == encoding_rs::UTF_16BE {
            let little = self.encoding == encoding_rs::UTF_16LE;
            let units = self.mark.then_some(0xFEFF).into_iter().chain(text.encode_utf16());
            return (units.flat_map(|u| if little { u.to_le_bytes() } else { u.to_be_bytes() }).collect(), *self);
        }
        if self.encoding == encoding_rs::UTF_8 {
            return (if self.mark { [b"\xEF\xBB\xBF", text.as_bytes()].concat() } else { text.as_bytes().to_vec() }, *self);
        }
        let (bytes, _, missing) = self.encoding.encode(text);
        if missing { (text.as_bytes().to_vec(), Self { ends: self.ends, ..Self::default() }) } else { (bytes.into_owned(), *self) }
    }
}

/// How every line break of `text` is written, where they are one way.
fn ends_of(text: &str) -> Ends {
    let bytes = text.as_bytes();
    let (mut both, mut feeds, mut returns) = (0usize, 0usize, 0usize);
    for (i, b) in bytes.iter().enumerate() {
        match b {
            b'\r' if bytes.get(i + 1) == Some(&b'\n') => both += 1,
            b'\r' => returns += 1,
            b'\n' if i == 0 || bytes[i - 1] != b'\r' => feeds += 1,
            _ => {}
        }
    }
    match (both, feeds, returns) {
        (1.., 0, 0) => Ends::CrLf,
        (0, 0, 1..) => Ends::Cr,
        _ => Ends::Kept,
    }
}

/// `text` with every line break written `\n`.
pub fn plain_ends(text: &str) -> std::borrow::Cow<'_, str> {
    if text.contains('\r') { text.replace("\r\n", "\n").replace('\r', "\n").into() } else { text.into() }
}

/// `now`, a text with plain line breaks made from `old` by editing it, with
/// each line `old` has too written with the break it has there, and a new
/// one with that of the line it stands for or follows. For a file that
/// writes its breaks several ways: only the lines written in change.
pub fn keep_ends(old: &str, now: &str) -> String {
    if !old.contains('\r') {
        return now.to_string();
    }
    let was = lines_with_ends(old);
    let is = lines_with_ends(now);
    // The lines at both ends are nearly all of them.
    let head = was.iter().zip(&is).take_while(|(a, b)| a.0 == b.0 && a.1.is_empty() == b.1.is_empty()).count();
    let most = was.len().min(is.len()) - head;
    let tail = was.iter().rev().zip(is.iter().rev()).take(most).take_while(|(a, b)| a.0 == b.0 && a.1.is_empty() == b.1.is_empty()).count();
    let (a, b) = (head..was.len() - tail, head..is.len() - tail);
    let words = |lines: &[(&str, &str)]| lines.iter().map(|l| l.0.to_string()).collect::<Vec<_>>();
    // For each line there is now, the one before that it was.
    let mut from: Vec<Option<usize>> = (0..head).map(Some).collect();
    for op in similar::capture_diff_slices(similar::Algorithm::Myers, &words(&was[a.clone()]), &words(&is[b])) {
        let (_, old, new) = op.as_tag_tuple();
        from.extend((0..new.len()).map(|i| (i < old.len()).then_some(a.start + old.start + i)));
    }
    from.extend((was.len() - tail..was.len()).map(Some));
    let first = was.iter().map(|l| l.1).find(|e| !e.is_empty()).unwrap_or("\n");
    let (mut out, mut last) = (String::with_capacity(old.len().max(now.len())), first);
    for ((words, end), from) in is.iter().zip(from) {
        out.push_str(words);
        if !end.is_empty() {
            last = from.map(|i| was[i].1).filter(|e| !e.is_empty()).unwrap_or(last);
            out.push_str(last);
        }
    }
    out
}

/// The lines of a text, each with its break, however that is written; the
/// last has none, and is empty where the text ends in one.
fn lines_with_ends(text: &str) -> Vec<(&str, &str)> {
    let (mut out, mut from) = (Vec::new(), 0);
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let end = match bytes[i] {
            b'\r' if bytes.get(i + 1) == Some(&b'\n') => 2,
            b'\r' | b'\n' => 1,
            _ => 0,
        };
        if end > 0 {
            out.push((&text[from..i], &text[i..i + end]));
            from = i + end;
        }
        i += end.max(1);
    }
    out.push((&text[from..], ""));
    out
}

/// A place in `text` as one in the same text with plain line breaks, and
/// back.
pub fn plain_place(text: &str, at: usize) -> usize {
    let head = &text.as_bytes()[..at.min(text.len())];
    head.len() - head.windows(2).filter(|w| w == b"\r\n").count()
}

pub fn own_place(text: &str, plain: usize) -> usize {
    let bytes = text.as_bytes();
    let (mut at, mut seen) = (0, 0);
    while at < bytes.len() && seen < plain {
        at += if bytes[at..].starts_with(b"\r\n") { 2 } else { 1 };
        seen += 1;
    }
    at
}

/// A text file's words with plain line breaks, and how it writes them, plain
/// UTF-8 or another. None for what is no text.
pub fn read(bytes: Vec<u8>) -> Option<(Coding, String)> {
    let (how, text) = match decode(&bytes) {
        Some(found) => found,
        None if bytes.iter().take(8192).any(|b| *b == 0) => return None,
        None => (Coding::default(), String::from_utf8(bytes).ok()?),
    };
    Some(how.with_plain_ends(text))
}

/// The words of a file that is not plain UTF-8, and how it writes them, its
/// line breaks as they are. None for one that is, and for one that is no
/// text or is UTF-8 with bytes in it that are none.
pub fn decode(bytes: &[u8]) -> Option<(Coding, String)> {
    if let Some((encoding, mark)) = encoding_rs::Encoding::for_bom(bytes) {
        let (text, bad) = encoding.decode_without_bom_handling(&bytes[mark..]);
        return (!bad).then(|| (Coding { encoding, mark: true, ends: Ends::Kept }, text.into_owned()));
    }
    if bytes.iter().take(8192).any(|b| *b == 0) {
        return wide(bytes);
    }
    if std::str::from_utf8(bytes).is_ok() {
        return None;
    }
    let (good, long, bad) = utf8_in(bytes);
    if good > 4 * bad {
        return None;
    }
    let read = |encoding: &'static encoding_rs::Encoding| {
        let (text, bad) = encoding.decode_without_bom_handling(bytes);
        (!bad).then(|| (Coding { encoding, mark: false, ends: Ends::Kept }, text.into_owned()))
    };
    // Nearly every pair of bytes is a character of GB18030, so the others are
    // looked for first, by what only a text of theirs is full of.
    if let Some(found) = read(encoding_rs::SHIFT_JIS).filter(|(_, text)| is_japanese(text)) {
        return Some(found);
    }
    let pairs = pairs(bytes);
    if let Some(found) = read(encoding_rs::EUC_KR).filter(|_| is_korean(&pairs)) {
        return Some(found);
    }
    if let Some(found) = read(encoding_rs::BIG5).filter(|_| is_big5(&pairs)) {
        return Some(found);
    }
    // Western accents read as odd pairs in an Asian encoding: a text that is
    // nearly all ASCII with lone high bytes is Western.
    let western = lone_highs(bytes);
    if let Some(found) = read(encoding_rs::GB18030).filter(|_| !western) {
        return Some(found);
    }
    // The Western page takes any bytes at all, so those of a UTF-8 text cut
    // in a character are told from it here: read as Western, one Chinese
    // character typed wrote every other one down as three wrong ones.
    if long > 0 || good >= bad {
        return None;
    }
    read(encoding_rs::SHIFT_JIS).filter(|_| !western).or_else(|| read(encoding_rs::WINDOWS_1252))
}

/// A text of UTF-16 with no mark at its head, as some Windows and Java
/// programs write one: the zeros of its plain letters all stand on one side of
/// their pairs, and read so it has no character a text has no use for.
fn wide(bytes: &[u8]) -> Option<(Coding, String)> {
    let head = &bytes[..bytes.len().min(8192) & !1];
    let zeros = |side: usize| head.iter().skip(side).step_by(2).filter(|b| **b == 0).count();
    let encoding = match (zeros(0), zeros(1)) {
        (0, low) if low * 20 >= head.len() / 2 => encoding_rs::UTF_16LE,
        (high, 0) if high * 20 >= head.len() / 2 => encoding_rs::UTF_16BE,
        _ => return None,
    };
    let (text, bad) = encoding.decode_without_bom_handling(bytes);
    let odd = |c: char| c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\u{c}' | '\u{1b}') || matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{fff0}'..='\u{ffff}');
    (!bad && !text.contains(odd)).then(|| (Coding { encoding, mark: false, ends: Ends::Kept }, text.into_owned()))
}

/// Whether a file of these bytes holds `text`, as its editors have it or
/// with the line breaks it writes.
pub fn holds(bytes: &[u8], text: &str) -> bool {
    let (how, words) = match decode(bytes) {
        Some(read) => read,
        None => match std::str::from_utf8(bytes) {
            Ok(words) => (Coding::default(), words.to_string()),
            Err(_) => return false,
        },
    };
    words == text || how.with_plain_ends(words).1 == text
}

/// How many characters above ASCII are written in UTF-8 here, how many of
/// them in three bytes or more, and how many stretches are none of it.
fn utf8_in(bytes: &[u8]) -> (usize, usize, usize) {
    let (mut good, mut long, mut bad) = (0, 0, 0);
    for chunk in bytes.utf8_chunks() {
        for c in chunk.valid().chars().filter(|c| !c.is_ascii()) {
            good += 1;
            long += usize::from(c.len_utf8() > 2);
        }
        bad += usize::from(!chunk.invalid().is_empty());
    }
    (good, long, bad)
}

/// The two-byte characters of a text in one of the encodings that begin
/// them with 0x81 to 0xFE.
fn pairs(bytes: &[u8]) -> Vec<(u8, u8)> {
    let (mut out, mut i) = (Vec::new(), 0);
    while i < bytes.len() {
        match (bytes[i], bytes.get(i + 1)) {
            (0x81..=0xFE, Some(next)) => {
                out.push((bytes[i], *next));
                i += 2;
            }
            _ => i += 1,
        }
    }
    out
}

/// Whether a text read as Shift JIS is Japanese: a good part of it is kana,
/// whose bytes are rare characters in Chinese.
fn is_japanese(text: &str) -> bool {
    let above = text.chars().filter(|c| !c.is_ascii()).count();
    let kana = text.chars().filter(|c| matches!(c, '\u{3041}'..='\u{30FE}')).count();
    kana >= 3 && kana * 6 >= above
}

/// Whether nearly all of `pairs` begin in `leads` (or are signs, from 0xA1 to
/// 0xA3) and at least one in twelve is one of `common`.
fn is_of(pairs: &[(u8, u8)], leads: std::ops::RangeInclusive<u8>, common: &[(u8, u8)]) -> bool {
    let words = pairs.iter().filter(|p| !(0xA1..=0xA3).contains(&p.0)).count();
    let own = pairs.iter().filter(|p| leads.contains(&p.0)).count();
    let known = pairs.iter().filter(|p| common.contains(p)).count();
    words >= 8 && own * 20 >= words * 19 && known * 12 >= words
}

/// The commonest syllables of Korean are rare characters in Chinese, and
/// all of hangul begins under 0xC9, where Chinese has half its characters
/// past it.
fn is_korean(pairs: &[(u8, u8)]) -> bool {
    let common = [(0xC0, 0xCC), (0xB4, 0xD9), (0xC0, 0xC7), (0xB4, 0xC2), (0xC0, 0xBB), (0xBF, 0xA1), (0xB0, 0xA1), (0xB0, 0xED), (0xC7, 0xCF), (0xC0, 0xBA), (0xC1, 0xF6), (0xB1, 0xE2), (0xB8, 0xA6), (0xBB, 0xE7), (0xC7, 0xD1), (0xBC, 0xAD), (0xB7, 0xCE), (0xB5, 0xB5)];
    is_of(pairs, 0xB0..=0xC8, &common)
}

/// Big5's common characters begin from 0xA4 to 0xC6, and end below 0x7F more
/// than a third of the time, which GB2312's never do.
fn is_big5(pairs: &[(u8, u8)]) -> bool {
    let common = [(0xAA, 0xBA), (0xAC, 0x4F), (0xA4, 0x40), (0xA4, 0xA3), (0xA7, 0xDA), (0xA6, 0x62), (0xA6, 0xB3), (0xA4, 0x46), (0xA4, 0x48), (0xB3, 0x6F), (0xA5, 0x4C), (0xA4, 0xA4), (0xA8, 0xD3), (0xA4, 0x6A), (0xAD, 0xD3), (0xA4, 0x57), (0xAC, 0xB0), (0xA9, 0x4D), (0xB0, 0xEA), (0xA5, 0x58), (0xA6, 0x5E), (0xA5, 0x48), (0xAD, 0x6E), (0xAE, 0xC9)];
    let low = pairs.iter().filter(|p| p.1 < 0x7F).count();
    low * 8 >= pairs.len() && is_of(pairs, 0xA4..=0xC6, &common)
}

/// Whether most bytes above ASCII stand alone between ASCII ones, as an
/// accented letter does in a Western word and no Chinese character does.
fn lone_highs(bytes: &[u8]) -> bool {
    let (mut lone, mut all) = (0usize, 0usize);
    for (i, b) in bytes.iter().enumerate().filter(|(_, b)| **b >= 0x80) {
        let _ = b;
        all += 1;
        let before = i > 0 && bytes[i - 1] >= 0x80;
        let after = bytes.get(i + 1).is_some_and(|b| *b >= 0x80);
        lone += usize::from(!before && !after);
    }
    all > 0 && lone * 2 > all
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_way_of_writing_is_chosen_and_read_again() {
        use super::{choices, Coding, Ends};
        let words = "世界\n地图\n";
        for choice in choices() {
            let to = Coding::default().in_encoding(choice).unwrap().in_ends(Ends::CrLf);
            assert_eq!(to.choice(), choice);
            if !to.has_all(words) {
                continue;
            }
            let (bytes, wrote) = to.write(words);
            assert_eq!(wrote, to);
            let (coding, text, bad) = to.read(&bytes);
            assert_eq!((coding, text.as_str(), bad), (to, words, false), "{choice}");
        }
        assert!(!Coding::default().in_encoding("Windows-1252").unwrap().has_all(words));
        assert!(Coding::default().in_encoding("Big5").unwrap().read(&[0xFF, 0xFF, b'a']).2);
    }

    use super::*;

    #[test]
    fn a_file_is_written_back_as_it_was() {
        let words = "\u{4e16}\u{754c}, hello\n";
        for (encoding, mark) in [(encoding_rs::GB18030, false), (encoding_rs::UTF_16LE, true), (encoding_rs::UTF_16BE, true), (encoding_rs::UTF_8, true)] {
            let coding = Coding { encoding, mark, ends: Ends::Kept };
            let bytes = coding.encode(words);
            let (how, text) = decode(&bytes).expect("not plain");
            assert_eq!((how, text.as_str()), (coding, words));
            assert_eq!(how.encode(&text), bytes);
        }
        assert!(decode(words.as_bytes()).is_none());
        let (how, text) = decode(b"caf\xe9 au lait").unwrap();
        assert_eq!((how.name(), text.as_str()), ("windows-1252", "caf\u{e9} au lait"));
        // A character the file cannot write makes it UTF-8.
        assert_eq!(how.encode("\u{4e16}"), "\u{4e16}".as_bytes());
    }

    #[test]
    fn wide_text_with_no_mark_is_read() {
        let words = "Gr\u{fc}\u{df}e, \u{4f60}\u{597d}\r\nplain letters after them\r\n";
        for encoding in [encoding_rs::UTF_16LE, encoding_rs::UTF_16BE] {
            let coding = Coding { encoding, mark: false, ends: Ends::Kept };
            let bytes = coding.encode(words);
            assert_eq!(decode(&bytes), Some((coding, words.to_string())));
            let (how, text) = read(bytes.clone()).unwrap();
            assert_eq!(how.encode(&text), bytes);
        }
        // Zeros in what is no such text: a program's bytes, a text with a few of them.
        assert_eq!(decode(b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0"), None);
        assert_eq!(decode(b"a line with one \0 in it, and more words after it"), None);
        assert_eq!(decode(&[1, 0, 2, 0, 3, 0, 4, 0]), None);
    }

    #[test]
    fn a_files_line_breaks_are_written_back() {
        for (written, ends) in [("a\r\nb\r\n\r\nc", Ends::CrLf), ("a\rb\r", Ends::Cr), ("a\nb\n", Ends::Kept), ("a\r\nb\nc\r\n", Ends::Kept), ("a\nb\rc", Ends::Kept), ("one line", Ends::Kept)] {
            let (how, text) = Coding::default().with_plain_ends(written.into());
            assert_eq!(how.ends(), ends, "{written:?}");
            assert_eq!(how.encode(&text), written.as_bytes());
            assert_eq!(text.contains('\r'), ends == Ends::Kept && written.contains('\r'));
        }
        let (how, text) = Coding::default().with_plain_ends("a\r\nb\r\n".into());
        assert_eq!(how.encode(&text.replace('b', "b\nc")), b"a\r\nb\r\nc\r\n");
        // What an earlier version kept as it was typed is the same words.
        assert_eq!(how.plain_text("a\r\nbx\r\n"), "a\nbx\n");
        assert_eq!(how.encode("a\r\nb\n"), b"a\r\nb\r\n");
    }

    #[test]
    fn a_file_is_known_to_hold_what_was_typed_in_it() {
        assert!(holds(b"a\r\nb\r\n", "a\nb\n") && holds(b"a\r\nb\r\n", "a\r\nb\r\n") && holds(b"caf\xe9", "caf\u{e9}"));
        assert!(!holds(b"a\r\nb\r\n", "a\nc\n") && !holds(b"\xff\xff\xe4\xb8\x96\xe4\xb8\x96", "a"));
    }

    #[test]
    fn only_the_lines_written_in_change_their_breaks() {
        let old = "a\r\nb\nc\r\nd\re\n";
        assert_eq!(keep_ends(old, "a\nb\nc\nd\ne\n"), old);
        assert_eq!(keep_ends(old, "a\nbx\nc\nd\ne\n"), "a\r\nbx\nc\r\nd\re\n");
        assert_eq!(keep_ends(old, "a\nnew\nb\nc\nd\ne\n"), "a\r\nnew\r\nb\nc\r\nd\re\n");
        assert_eq!(keep_ends(old, "ax\nb\nc\nd\nex\n"), "ax\r\nb\nc\r\nd\rex\n");
        assert_eq!(keep_ends(old, "a\nb\nd\ne"), "a\r\nb\nd\re");
        assert_eq!(keep_ends("a\r\nb", "a\nb\nc\n"), "a\r\nb\r\nc\r\n");
        let text = "a\r\nb\nc\r\nd";
        for at in [0, 1, 3, 4, 5, 6, 8, 9] {
            assert_eq!(own_place(text, plain_place(text, at)), at);
        }
    }

    #[test]
    fn a_broken_utf8_file_is_no_other_encoding() {
        let words = "日志 第一行\n第二行，世界\n".as_bytes();
        assert!(decode(&words[..words.len() - 2]).is_none());
        assert!(decode(&[words, b"\xff\n", words].concat()).is_none());
        assert!(decode(b"caf\xc3\xa9 au lait \xc3 deux caf\xc3\xa9s\n").is_none());
    }

    #[test]
    fn an_encoding_is_told_by_what_is_written_in_it() {
        let ja = "設定ファイルを読み込みました。エラーはありません。\nカタカナとひらがなの文章です。\n";
        let kana = "データベースサーバー\n";
        let ko = "안녕하세요. 이 파일은 한국어로 작성된 문서입니다. 모든 내용은 시험을 위한 것이고 다른 뜻은 없습니다.\n";
        let tw = "這是一個測試檔案，裡面的內容都是中文。我們在這裡寫了一些常用的字，看看是不是能讀出來。\n";
        let cn = "这是一个测试文件，里面的内容都是中文。我们在这里写了一些常用的字，看看是不是能读出来。\n";
        let poem = "床前明月光，疑是地上霜。举头望明月，低头思故乡。\n";
        let fr = "La société a été créée à Orléans. Où êtes-vous né ? Ça dépend, déjà là.\n";
        let de = "Über Äpfel und Öl: größer, Straße, Mädchen, schön, Tür.\n";
        for (words, encoding) in [(ja, encoding_rs::SHIFT_JIS), (kana, encoding_rs::SHIFT_JIS), (ko, encoding_rs::EUC_KR), (tw, encoding_rs::BIG5), (cn, encoding_rs::GB18030), (poem, encoding_rs::GB18030), ("繁體字也可以寫在這裡", encoding_rs::GB18030), ("你好", encoding_rs::GB18030), (fr, encoding_rs::WINDOWS_1252), (de, encoding_rs::WINDOWS_1252)] {
            let bytes = encoding.encode(words).0;
            let (how, text) = decode(&bytes).expect(words);
            assert_eq!((how.name(), text.as_str()), (encoding.name(), words));
            assert_eq!(how.encode(&text), *bytes);
        }
    }

    #[test]
    fn what_it_could_not_write_in_is_said() {
        let (how, _) = decode(b"caf\xe9 au lait").unwrap();
        assert_eq!(how.write("caf\u{e9}").1, how);
        assert!(how.write("\u{4e16}").1.is_plain());
    }
}
