//! Words set on a page: broken into lines at a width, each letter by a face every PDF reader has where that has it, else out of a face of the system's, which the file then carries cut down to the letters used.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::sync::Arc;

use super::mark::{Family, Type};
use super::val::{name, num, Dic, Id, Val};
use super::widths;

/// A line's height, and its baseline under its top, by the size.
pub const LINE: f64 = 1.2;
const BASE: f64 = 0.95;
/// The room between a box and the words in it.
pub const PAD: f64 = 2.;
/// The faces came before it, and a Mac's Helvetica draws one wider than its room, over the figure after it: it is out of another face where there is one.
const EURO: char = '\u{20ac}';
/// How many letters are set at most: past it a box is a stranger's.
const MOST: usize = 100_000;

/// A face's file.
#[derive(Clone)]
pub struct FaceFile {
    /// What tells it from another.
    pub key: String,
    pub data: Arc<dyn AsRef<[u8]> + Send + Sync>,
    pub index: u32,
}

impl FaceFile {
    pub fn has(&self, c: char) -> bool {
        ttf_parser::Face::parse((*self.data).as_ref(), self.index).is_ok_and(|f| f.glyph_index(c).is_some())
    }
}

/// Which face of the system's has a letter.
pub trait Faces: Send + Sync {
    fn holding(&self, c: char, bold: bool) -> Option<FaceFile>;
}

/// None is asked for, as where only what every reader has is written.
pub struct NoFaces;

impl Faces for NoFaces {
    fn holding(&self, _: char, _: bool) -> Option<FaceFile> {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Letter {
    c: char,
    /// 0 for the face every reader has, else one of the system's.
    face: usize,
    /// Its code in the first, its glyph in the others.
    code: u16,
    /// Of the size.
    wide: f64,
}

#[derive(Default)]
pub struct Set {
    lines: Vec<Vec<Letter>>,
    files: Vec<FaceFile>,
}

/// A letter's code in Windows-1252, which the faces every reader has are written by.
fn code_of(c: char) -> Option<u8> {
    match c {
        ' '..='~' | '\u{a0}'..='\u{ff}' => Some(c as u8),
        _ if (c as u32) < 0x100 => None,
        _ => {
            let mut utf8 = [0; 4];
            let (bytes, _, lost) = encoding_rs::WINDOWS_1252.encode(c.encode_utf8(&mut utf8));
            (!lost && bytes.len() == 1).then(|| bytes[0])
        }
    }
}

pub(super) fn wide_of(face: &Type, code: u8) -> f64 {
    let all = match (face.family, face.bold, face.italic) {
        (Family::Mono, ..) => return 0.6,
        (Family::Sans, false, _) => &widths::HELVETICA,
        (Family::Sans, true, _) => &widths::HELVETICA_BOLD,
        (Family::Serif, false, false) => &widths::TIMES,
        (Family::Serif, true, false) => &widths::TIMES_BOLD,
        (Family::Serif, false, true) => &widths::TIMES_ITALIC,
        (Family::Serif, true, true) => &widths::TIMES_BOLD_ITALIC,
    };
    all.get((code as usize).wrapping_sub(32)).copied().unwrap_or(0) as f64 / 1000.
}

/// The name of a face every reader has.
pub(super) fn base_font(face: &Type) -> &'static str {
    match (face.family, face.bold, face.italic) {
        (Family::Sans, false, false) => "Helvetica",
        (Family::Sans, true, false) => "Helvetica-Bold",
        (Family::Sans, false, true) => "Helvetica-Oblique",
        (Family::Sans, true, true) => "Helvetica-BoldOblique",
        (Family::Serif, false, false) => "Times-Roman",
        (Family::Serif, true, false) => "Times-Bold",
        (Family::Serif, false, true) => "Times-Italic",
        (Family::Serif, true, true) => "Times-BoldItalic",
        (Family::Mono, false, false) => "Courier",
        (Family::Mono, true, false) => "Courier-Bold",
        (Family::Mono, false, true) => "Courier-Oblique",
        (Family::Mono, true, true) => "Courier-BoldOblique",
    }
}

/// Whether a line may end between two letters.
fn parts(a: char, b: char) -> bool {
    let wide = |c: char| matches!(c as u32, 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFF60 | 0x20000..=0x3FFFF);
    let closes = |c: char| "、。，．：；！？」』】〕）〉》”’…ー々%,.:;!?)]}".contains(c);
    let opens = |c: char| "「『【〔（〈《“‘([{".contains(c);
    a == ' ' && b != ' ' || a == '-' && b.is_alphabetic() || (wide(a) || wide(b)) && b != ' ' && !closes(b) && !opens(a)
}

/// Words set in lines `wide` at most, or in one a line of theirs where there is no width.
pub fn set(words: &str, face: &Type, wide: Option<f64>, faces: &dyn Faces) -> Set {
    let mut files: Vec<FaceFile> = Vec::new();
    let mut of: BTreeMap<char, usize> = BTreeMap::new();
    for c in words.chars().take(MOST).filter(|c| !c.is_control() && (code_of(*c).is_none() || *c == EURO)) {
        of.entry(c).or_insert_with(|| {
            let Some(file) = faces.holding(c, face.bold) else { return 0 };
            match files.iter().position(|f| f.key == file.key) {
                Some(at) => at + 1,
                None => {
                    files.push(file);
                    files.len()
                }
            }
        });
    }
    let datas: Vec<Arc<dyn AsRef<[u8]> + Send + Sync>> = files.iter().map(|f| f.data.clone()).collect();
    let read: Vec<Option<ttf_parser::Face<'_>>> = datas.iter().zip(&files).map(|(d, f)| ttf_parser::Face::parse((**d).as_ref(), f.index).ok()).collect();
    let letter = |c: char| {
        let c = if c == '\t' { ' ' } else { c };
        if let Some(code) = code_of(c).filter(|_| c != EURO || of.get(&EURO).is_none_or(|at| *at == 0)) {
            return Letter { c, face: 0, code: code as u16, wide: wide_of(face, code) };
        }
        let at = of.get(&c).copied().unwrap_or(0);
        let known = at.checked_sub(1).and_then(|ix| read[ix].as_ref()).and_then(|f| {
            let glyph = f.glyph_index(c)?;
            Some((glyph.0, f.glyph_hor_advance(glyph).unwrap_or(0) as f64 / f.units_per_em().max(1) as f64))
        });
        match known {
            Some((glyph, wide)) => Letter { c, face: at, code: glyph, wide },
            None => Letter { c, face: 0, code: b'?' as u16, wide: wide_of(face, b'?') },
        }
    };
    let most = wide.map_or(f64::MAX, |w| w / (face.size as f64).max(0.1));
    let mut lines = Vec::new();
    let mut left = MOST;
    for para in words.split('\n') {
        let all: Vec<Letter> = para.chars().filter(|c| !c.is_control() || *c == '\t').take(left).map(letter).collect();
        left -= all.len();
        let (mut from, mut long, mut cut) = (0, 0., None);
        let mut ix = 0;
        while ix < all.len() {
            if ix > from && parts(all[ix - 1].c, all[ix].c) {
                cut = Some(ix);
            }
            // Room at a line's end is no reason to break it.
            if long + all[ix].wide > most && ix > from && all[ix].c != ' ' {
                let to = cut.unwrap_or(ix);
                lines.push(all[from..to].to_vec());
                (from, long, cut) = (to, all[to..ix].iter().map(|l| l.wide).sum(), None);
                continue;
            }
            long += all[ix].wide;
            ix += 1;
        }
        lines.push(all[from..].to_vec());
    }
    drop(read);
    Set { lines, files }
}

impl Set {
    pub fn lines(&self) -> usize {
        self.lines.len()
    }

    /// How wide the longest line stands, of a size of one.
    pub fn wide(&self) -> f64 {
        self.lines.iter().map(|l| long(l)).fold(0., f64::max)
    }

    #[cfg(test)]
    fn said(&self) -> Vec<String> {
        self.lines.iter().map(|l| l.iter().map(|l| l.c).collect()).collect()
    }

    /// How the words are drawn in a box `size` with its foot at the origin, the first line at its top or, for a field of one line, in its middle; and the faces that takes, made by `make`.
    pub(super) fn draw(&self, face: &Type, (w, h): (f64, f64), middle: bool, comb: Option<usize>, res: &mut Dic, make: &mut dyn FnMut(Val) -> Id) -> Vec<u8> {
        let size = face.size as f64;
        let mut out = Vec::new();
        let [r, g, b] = face.ink.map(|v| num(v as f64));
        out.extend(format!("BT {r} {g} {b} rg\n").bytes());
        let mut fonts = Dic::default();
        fonts.put("F0", Val::Dict(plain_font(face)));
        let cut: Vec<Option<Cut>> = (1..=self.files.len()).map(|ix| self.cut(ix)).collect();
        for (ix, cut) in cut.iter().enumerate() {
            if let Some(font) = cut.as_ref().and_then(|c| embedded(c, make)) {
                fonts.put(&format!("F{}", ix + 1), Val::Ref(font));
            }
        }
        let top = if middle { h / 2. + size * LINE * self.lines.len() as f64 / 2. } else { h - PAD };
        let mut font = usize::MAX;
        for (n, line) in self.lines.iter().enumerate() {
            let y = top - size * (BASE + LINE * n as f64);
            if let Some(cells) = comb.filter(|c| *c > 0) {
                // A box a letter.
                let cell = w / cells as f64;
                for (ix, l) in line.iter().take(cells).enumerate() {
                    let x = cell * ix as f64 + (cell - l.wide * size) / 2.;
                    self.run(std::slice::from_ref(l), (x, y), size, &cut, &mut font, &mut out);
                }
                continue;
            }
            let room = w - 2. * PAD - long(line) * size;
            let mut x = PAD + match face.align {
                1 => room / 2.,
                2 => room,
                _ => 0.,
            };
            for run in line.chunk_by(|a, b| a.face == b.face) {
                self.run(run, (x, y), size, &cut, &mut font, &mut out);
                x += run.iter().map(|l| l.wide).sum::<f64>() * size;
            }
        }
        out.extend(b"ET\n");
        res.put("Font", Val::Dict(fonts));
        out
    }

    fn run(&self, run: &[Letter], (x, y): (f64, f64), size: f64, cut: &[Option<Cut>], font: &mut usize, out: &mut Vec<u8>) {
        let Some(first) = run.first() else { return };
        let mut said = Vec::new();
        for l in run {
            match l.face {
                0 => said.push(l.code as u8),
                n => {
                    let Some(cut) = &cut[n - 1] else { return };
                    said.extend(cut.to.get(l.code).unwrap_or(0).to_be_bytes());
                }
            }
        }
        if *font != first.face {
            *font = first.face;
            out.extend(format!("/F{} {} Tf\n", first.face, num(size)).bytes());
        }
        out.extend(format!("1 0 0 1 {} {} Tm ", num(x), num(y)).bytes());
        Val::Str(said).write(out, None);
        out.extend(b" Tj\n");
    }

    /// The letters used of the `ix`th face of the system's.
    fn cut(&self, ix: usize) -> Option<Cut> {
        let file = &self.files[ix - 1];
        let data: &[u8] = (*file.data).as_ref();
        let mut to = subsetter::GlyphRemapper::new();
        let mut used = BTreeMap::new();
        for l in self.lines.iter().flatten().filter(|l| l.face == ix) {
            used.insert(to.remap(l.code), (l.c, l.wide));
        }
        if used.is_empty() {
            return None;
        }
        let made = subsetter::subset(data, file.index, &to).ok()?;
        let face = ttf_parser::Face::parse(data, file.index).ok()?;
        let unit = 1000. / face.units_per_em().max(1) as f64;
        let name = face.names().into_iter().filter(|n| n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME).find_map(|n| n.to_string()).unwrap_or_default();
        let name: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        let b = face.global_bounding_box();
        let bounds = [b.x_min, b.y_min, b.x_max, b.y_max].map(|v| v as f64 * unit);
        Some(Cut { to, used, made, name: if name.is_empty() { "Face".into() } else { name }, bounds, up: face.ascender() as f64 * unit, down: face.descender() as f64 * unit })
    }
}

fn long(line: &[Letter]) -> f64 {
    let end = line.iter().rposition(|l| l.c != ' ').map_or(0, |n| n + 1);
    line[..end].iter().map(|l| l.wide).sum()
}

/// A face cut down to the letters used.
struct Cut {
    to: subsetter::GlyphRemapper,
    /// By its glyph in the cut face, each letter and how wide it is.
    used: BTreeMap<u16, (char, f64)>,
    made: Vec<u8>,
    name: String,
    bounds: [f64; 4],
    up: f64,
    down: f64,
}

/// A face every reader has, with how wide its letters are here, since each reader has a face of its own for it.
pub(super) fn plain_font(face: &Type) -> Dic {
    let wide = (32..=255).map(|code| Val::Int((wide_of(face, code) * 1000.).round() as i64)).collect();
    Dic::new([("Type", name("Font")), ("Subtype", name("Type1")), ("BaseFont", name(base_font(face))), ("Encoding", name("WinAnsiEncoding")), ("FirstChar", Val::Int(32)), ("LastChar", Val::Int(255)), ("Widths", Val::Arr(wide))])
}

pub(super) fn squeezed(data: &[u8]) -> Val {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    match z.write_all(data).and_then(|_| z.finish()) {
        Ok(small) if small.len() < data.len() => Val::Stream(Dic::new([("Filter", name("FlateDecode"))]), small),
        _ => Val::Stream(Dic::default(), data.to_vec()),
    }
}

/// The objects of a face the file carries, and the one that is its font.
fn embedded(cut: &Cut, make: &mut dyn FnMut(Val) -> Id) -> Option<Id> {
    let full = format!("{}+{}", tag(cut), cut.name);
    let post = cut.made.starts_with(b"OTTO");
    let data = if post { ttf_parser::RawFace::parse(&cut.made, 0).ok()?.table(ttf_parser::Tag::from_bytes(b"CFF "))? } else { &cut.made[..] };
    let mut file = squeezed(data);
    if let (Val::Stream(d, _), true) = (&mut file, post) {
        d.put("Subtype", name("CIDFontType0C"));
    }
    if let (Val::Stream(d, _), false) = (&mut file, post) {
        d.put("Length1", Val::Int(data.len() as i64));
    }
    let file = make(file);
    let about = make(Val::Dict(Dic::new([
        ("Type", name("FontDescriptor")),
        ("FontName", name(&full)),
        ("Flags", Val::Int(4)),
        ("FontBBox", super::val::nums(cut.bounds)),
        ("ItalicAngle", Val::Int(0)),
        ("Ascent", Val::Real(cut.up)),
        ("Descent", Val::Real(cut.down)),
        ("CapHeight", Val::Real(cut.up * 0.8)),
        ("StemV", Val::Int(80)),
        (if post { "FontFile3" } else { "FontFile2" }, Val::Ref(file)),
    ])));
    let wide = cut.used.iter().flat_map(|(glyph, (_, wide))| [Val::Int(*glyph as i64), Val::Arr(vec![Val::Real(wide * 1000.)])]).collect();
    let mut font = Dic::new([
        ("Type", name("Font")),
        ("Subtype", name(if post { "CIDFontType0" } else { "CIDFontType2" })),
        ("BaseFont", name(&full)),
        ("CIDSystemInfo", Val::Dict(Dic::new([("Registry", Val::Str(b"Adobe".to_vec())), ("Ordering", Val::Str(b"Identity".to_vec())), ("Supplement", Val::Int(0))]))),
        ("FontDescriptor", Val::Ref(about)),
        ("DW", Val::Int(1000)),
        ("W", Val::Arr(wide)),
    ]);
    if !post {
        font.put("CIDToGIDMap", name("Identity"));
    }
    let font = make(Val::Dict(font));
    // What each glyph says, for whoever chooses the words or looks for them.
    let mut map = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo <</Registry(Adobe)/Ordering(UCS)/Supplement 0>> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000><FFFF>\nendcodespacerange\n");
    let all: Vec<_> = cut.used.iter().collect();
    for some in all.chunks(100) {
        map += &format!("{} beginbfchar\n", some.len());
        for (glyph, (c, _)) in some {
            let mut units = [0; 2];
            let units: String = c.encode_utf16(&mut units).iter().map(|u| format!("{u:04X}")).collect();
            map += &format!("<{glyph:04X}><{units}>\n");
        }
        map += "endbfchar\n";
    }
    map += "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend";
    let map = make(squeezed(map.as_bytes()));
    Some(make(Val::Dict(Dic::new([("Type", name("Font")), ("Subtype", name("Type0")), ("BaseFont", name(&full)), ("Encoding", name("Identity-H")), ("DescendantFonts", Val::Arr(vec![Val::Ref(font)])), ("ToUnicode", Val::Ref(map))]))))
}

/// Six letters that tell one cut of a face from another.
fn tag(cut: &Cut) -> String {
    let sum = md5::compute(cut.used.values().map(|(c, _)| *c).collect::<String>());
    sum.0[..6].iter().map(|b| (b'A' + b % 26) as char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_break_where_a_line_is_full() {
        let face = Type { size: 10., ..Default::default() };
        let said = |words: &str, wide: f64| set(words, &face, Some(wide), &NoFaces).said();
        assert_eq!(said("one two three", 40.), ["one two ", "three"]);
        assert_eq!(said("one\n\ntwo", 400.), ["one", "", "two"]);
        // A word longer than the line goes on in the next.
        assert_eq!(said("abcdefghij", 28.), ["abcde", "fghij"]);
        assert_eq!(said("", 40.), [""]);
        assert!((set("Hello", &face, None, &NoFaces).wide() - 2.278).abs() < 0.001);
    }

    #[test]
    fn letters_of_the_west_are_every_readers() {
        assert_eq!((code_of('A'), code_of('é'), code_of('€'), code_of('你'), code_of('\u{81}')), (Some(65), Some(0xe9), Some(0x80), None, None));
        assert!(wide_of(&Type::default(), 0x7f) == 0. && wide_of(&Type::default(), 3) == 0.);
    }
}
