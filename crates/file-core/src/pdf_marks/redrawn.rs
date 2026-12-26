//! A page made of a picture of one: what a page is drawn over with is gone from it, since nothing of the page itself is left, only what was to be seen. Its letters that stayed stand over the picture unseen, so they are chosen and found as before.

use std::collections::HashMap;

use super::typeset::squeezed;
use super::val::{name, nums, Dic, Val};

/// A letter that stays: its words, and what takes a square of one, its foot the line it stands on, to its place on the page.
pub struct Stays {
    pub text: String,
    pub place: [f64; 6],
}

/// The page's paper, how the file turns it, and its picture: how large, three bytes a point, and what takes a square of one to where it goes.
pub struct Shot {
    pub paper: [f64; 4],
    pub turn: u8,
    pub size: (u32, u32),
    pub rgb: Vec<u8>,
    pub place: [f64; 6],
}

/// More than this squeezed, a picture in color is a photograph, and is kept as one.
const PLAIN: usize = 1_500_000;

/// A file of the one page. For a thread that may wait.
pub fn page(shot: &Shot, letters: &[Stays]) -> Option<Vec<u8>> {
    let (w, h) = shot.size;
    if shot.rgb.len() != w as usize * h as usize * 3 || w == 0 || h == 0 {
        return None;
    }
    let gray = shot.rgb.chunks_exact(3).all(|p| p[0] == p[1] && p[1] == p[2]);
    let kind = |space: &str| Dic::new([("Type", name("XObject")), ("Subtype", name("Image")), ("Width", Val::Int(w as i64)), ("Height", Val::Int(h as i64)), ("ColorSpace", name(space)), ("BitsPerComponent", Val::Int(8))]);
    let plain = |data: &[u8], space: &str| match squeezed(data) {
        Val::Stream(with, data) => {
            let mut dic = kind(space);
            with.0.into_iter().for_each(|(k, v)| dic.0.push((k, v)));
            Val::Stream(dic, data)
        }
        other => other,
    };
    let picture = if gray { plain(&shot.rgb.iter().step_by(3).copied().collect::<Vec<u8>>(), "DeviceGray") } else { plain(&shot.rgb, "DeviceRGB") };
    let picture = match picture {
        Val::Stream(_, data) if !gray && data.len() > PLAIN => {
            let mut jpeg = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 92).encode(&shot.rgb, w, h, image::ExtendedColorType::Rgb8).ok()?;
            let mut dic = kind("DeviceRGB");
            dic.put("Filter", name("DCTDecode"));
            Val::Stream(dic, jpeg)
        }
        picture => picture,
    };
    let said = |all: &[f64; 6]| all.iter().map(|v| super::val::num(*v)).collect::<Vec<_>>().join(" ");
    let mut drawn = format!("q\n{} cm\n/P Do\nQ\nBT\n3 Tr\n/F 1 Tf\n", said(&shot.place));
    let mut codes: HashMap<&str, u16> = HashMap::new();
    for l in letters {
        let next = codes.len() as u16 + 1;
        // More signs than a face has room for: the rest are to be seen and no more.
        if next == u16::MAX {
            break;
        }
        let code = *codes.entry(&l.text).or_insert(next);
        drawn += &format!("{} Tm\n<{code:04X}> Tj\n", said(&l.place));
    }
    drawn += "ET\n";
    let mut rows: Vec<(&str, u16)> = codes.into_iter().collect();
    rows.sort_by_key(|r| r.1);
    let mut words = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo<</Registry(Adobe)/Ordering(UCS)/Supplement 0>> def\n/CMapName/Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000><FFFF>\nendcodespacerange\n");
    for some in rows.chunks(100) {
        words += &format!("{} beginbfchar\n", some.len());
        for (text, code) in some {
            words += &format!("<{code:04X}><{}>\n", text.encode_utf16().map(|u| format!("{u:04X}")).collect::<String>());
        }
        words += "endbfchar\n";
    }
    words += "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n";
    let id = |n: i32| Val::Ref((n, 0));
    let face = "Unseen";
    let all = [
        Val::Dict(Dic::new([("Type", name("Catalog")), ("Pages", id(2))])),
        Val::Dict(Dic::new([("Type", name("Pages")), ("Kids", Val::Arr(vec![id(3)])), ("Count", Val::Int(1))])),
        Val::Dict(Dic::new([
            ("Type", name("Page")),
            ("Parent", id(2)),
            ("MediaBox", nums(shot.paper)),
            ("Rotate", Val::Int(shot.turn as i64 % 4 * 90)),
            ("Contents", id(4)),
            ("Resources", Val::Dict(Dic::new([("XObject", Val::Dict(Dic::new([("P", id(5))]))), ("Font", Val::Dict(Dic::new([("F", id(6))])))]))),
        ])),
        squeezed(drawn.as_bytes()),
        picture,
        Val::Dict(Dic::new([("Type", name("Font")), ("Subtype", name("Type0")), ("BaseFont", name(face)), ("Encoding", name("Identity-H")), ("DescendantFonts", Val::Arr(vec![id(7)])), ("ToUnicode", id(9))])),
        Val::Dict(Dic::new([
            ("Type", name("Font")),
            ("Subtype", name("CIDFontType2")),
            ("BaseFont", name(face)),
            ("CIDSystemInfo", Val::Dict(Dic::new([("Registry", Val::Str(b"Adobe".to_vec())), ("Ordering", Val::Str(b"Identity".to_vec())), ("Supplement", Val::Int(0))]))),
            ("DW", Val::Int(1000)),
            ("CIDToGIDMap", name("Identity")),
            ("FontDescriptor", id(8)),
        ])),
        Val::Dict(Dic::new([
            ("Type", name("FontDescriptor")),
            ("FontName", name(face)),
            ("Flags", Val::Int(4)),
            ("FontBBox", nums([0., -220., 1000., 880.])),
            ("ItalicAngle", Val::Int(0)),
            ("Ascent", Val::Int(880)),
            ("Descent", Val::Int(-220)),
            ("CapHeight", Val::Int(700)),
            ("StemV", Val::Int(80)),
        ])),
        squeezed(words.as_bytes()),
    ];
    let mut out = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut at = Vec::new();
    for (n, val) in all.iter().enumerate() {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n", n + 1).bytes());
        val.write(&mut out, None);
        out.extend(b"\nendobj\n");
    }
    let table = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f\r\n", at.len() + 1).bytes());
    at.iter().for_each(|a| out.extend(format!("{a:010} 00000 n\r\n").bytes()));
    out.extend(format!("trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{table}\n%%EOF\n", at.len() + 1).bytes());
    Some(out)
}
