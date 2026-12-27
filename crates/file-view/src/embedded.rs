//! The faces an Office file carries within it, so that it reads the same where
//! they are not installed.
//!
//! Word keeps each as a font file with its first 32 bytes mixed with a key
//! the font table names (ECMA-376 Part 1, 17.8.1). PowerPoint keeps each as
//! an Embedded OpenType file, as it is, mixed with a byte, or packed with
//! MicroType Express (`mtx.rs`).
//!
//! What comes from a file is a stranger's: no more than `MOST` faces and
//! `ROOM` bytes are taken, each is checked to be a font before it is used,
//! and none is handed to the system.

use std::io::Read;

const MOST: usize = 64;
const ROOM: usize = 64 << 20;

/// One face, under the name the text asks for it by.
pub struct Face {
    pub name: String,
    pub style: &'static str,
    pub data: Vec<u8>,
}

/// The faces in a Word or a PowerPoint file that are wanted, by their family and style: no other is read out of it, or unpacked.
pub fn faces(bytes: &[u8], wanted_here: impl Fn(&str, &str) -> bool) -> Vec<Face> {
    let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else { return Vec::new() };
    // What may still be taken, of the parts read and of the fonts they unpack to.
    let room = std::cell::Cell::new(ROOM);
    let mut part = |name: &str| -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let real = zip.file_names().find(|n| n.eq_ignore_ascii_case(name))?.to_string();
        zip.by_name(&real).ok()?.take(room.get() as u64 + 1).read_to_end(&mut out).ok()?;
        room.set(room.get().checked_sub(out.len())?);
        Some(out)
    };
    let mut text = |name: &str| part(name).map(|b| String::from_utf8_lossy(&b).into_owned());
    let mut wanted: Vec<(String, &'static str, String, Option<[u8; 16]>)> = Vec::new();
    if let Some((table, links)) = text("word/fontTable.xml").and_then(|t| Some((t, text("word/_rels/fontTable.xml.rels")?))) {
        for font in table.split("<w:font ").skip(1) {
            let font = font.split("</w:font>").next().unwrap_or(font);
            let name = said(font, "w:name").unwrap_or_default();
            for (tag, style) in [("<w:embedRegular ", "Regular"), ("<w:embedBold ", "Bold"), ("<w:embedItalic ", "Italic"), ("<w:embedBoldItalic ", "Bold Italic")] {
                let Some(embed) = font.split(tag).nth(1).and_then(|e| e.split('>').next()) else { continue };
                let key = match said(embed, "w:fontKey") {
                    Some(guid) => match key_of(&guid) {
                        Some(key) => Some(key),
                        None => continue,
                    },
                    None => None,
                };
                if let Some(at) = said(embed, "r:id").and_then(|id| linked(&links, &id)) {
                    wanted.push((name.clone(), style, format!("word/{at}"), key));
                }
            }
        }
    } else if let Some((deck, links)) = text("ppt/presentation.xml").and_then(|t| Some((t, text("ppt/_rels/presentation.xml.rels")?))) {
        for font in deck.split("<p:embeddedFont>").skip(1) {
            let font = font.split("</p:embeddedFont>").next().unwrap_or(font);
            let name = said(font, "typeface").unwrap_or_default();
            for (tag, style) in [("<p:regular ", "Regular"), ("<p:bold ", "Bold"), ("<p:italic ", "Italic"), ("<p:boldItalic ", "Bold Italic")] {
                let Some(embed) = font.split(tag).nth(1).and_then(|e| e.split('>').next()) else { continue };
                if let Some(at) = said(embed, "r:id").and_then(|id| linked(&links, &id)) {
                    wanted.push((name.clone(), style, format!("ppt/{at}"), None));
                }
            }
        }
    }
    let slides = wanted.first().is_some_and(|w| w.2.starts_with("ppt/"));
    wanted
        .into_iter()
        .take(MOST)
        .filter(|(name, style, ..)| wanted_here(name.trim(), style))
        .filter_map(|(name, style, at, key)| {
            let mut data = part(&at)?;
            if slides {
                let font = opened(&data, room.get())?;
                room.set(room.get().checked_sub(font.len().saturating_sub(data.len()))?);
                data = font;
            } else if let Some(key) = key {
                data.iter_mut().take(32).enumerate().for_each(|(i, b)| *b ^= key[i % 16]);
            }
            is_a_font(&data).then_some(Face { name, style, data })
        })
        .collect()
}

/// Whether the bytes begin as a font does. The engines read the rest, and take none that is broken.
fn is_a_font(data: &[u8]) -> bool {
    data.len() > 64 && matches!(data[..4], [0, 1, 0, 0]) || data.starts_with(b"OTTO") || data.starts_with(b"true") || data.starts_with(b"ttcf")
}

/// What a tag says under a name, its marks as letters.
fn said(tag: &str, name: &str) -> Option<String> {
    let (_, rest) = tag.split_once(&format!("{name}=\""))?;
    Some(rest.split('"').next()?.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"))
}

/// The part a link of this id goes to, within the package alone.
fn linked(links: &str, id: &str) -> Option<String> {
    let link = links.split("<Relationship ").skip(1).map(|l| l.split('>').next().unwrap_or(l)).find(|l| said(l, "Id").as_deref() == Some(id))?;
    let to = said(link, "Target").filter(|to| said(link, "TargetMode").as_deref() != Some("External") && !to.contains(".."))?;
    Some(to.trim_start_matches("/word/").trim_start_matches("/ppt/").trim_start_matches("./").to_string())
}

/// The key of `{XXXXXXXX-XXXX-...}`: its 16 bytes from the last to the first.
fn key_of(guid: &str) -> Option<[u8; 16]> {
    let digits: Vec<char> = guid.chars().filter(|c| !matches!(c, '{' | '}' | '-')).collect();
    let mut key = [0u8; 16];
    if digits.len() != 32 {
        return None;
    }
    for (i, pair) in digits.chunks(2).enumerate() {
        key[15 - i] = u8::from_str_radix(&pair.iter().collect::<String>(), 16).ok()?;
    }
    Some(key)
}

/// The font within an Embedded OpenType file (the W3C's note of March 5, 2008), where it comes to no more than `most` bytes.
fn opened(eot: &[u8], most: usize) -> Option<Vec<u8>> {
    const PACKED: u32 = 0x4;
    const MIXED: u32 = 0x1000_0000;
    // One kept as it is.
    if matches!(eot.get(..4)?, [0, 1, 0, 0] | b"OTTO" | b"ttcf" | b"true") {
        return Some(eot.to_vec());
    }
    let number = |at: usize| Some(u32::from_le_bytes(eot.get(at..at + 4)?.try_into().ok()?));
    let (whole, long, flags) = (number(0)? as usize, number(4)? as usize, number(12)?);
    if eot.get(34..36)? != [0x4c, 0x50] || whole > eot.len() || long == 0 || long > whole {
        return None;
    }
    // The font is the file's last part.
    let mut data = eot.get(whole - long..whole)?.to_vec();
    if flags & MIXED != 0 {
        data.iter_mut().for_each(|b| *b ^= 0x50);
    }
    // Packed first and mixed after.
    if flags & PACKED != 0 { crate::mtx::opened(&data, most) } else { Some(data) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACE: &[u8] = include_bytes!("../tests/files/probe-one.ttf");

    fn packed(parts: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write as _;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, data) in parts {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn a_word_file_gives_its_faces() {
        let guid = "{00112233-4455-6677-8899-AABBCCDDEEFF}";
        let key = key_of(guid).unwrap();
        assert_eq!((key[0], key[15]), (0xff, 0x00));
        let mut mixed = FACE.to_vec();
        mixed.iter_mut().take(32).enumerate().for_each(|(i, b)| *b ^= key[i % 16]);
        let table = format!(r#"<w:fonts><w:font w:name="A &amp; B"><w:embedRegular r:id="rId1" w:fontKey="{guid}"/><w:embedBold r:id="rId2" w:fontKey="{guid}"/><w:embedItalic r:id="rId3"/></w:font></w:fonts>"#);
        let links = r#"<Relationships><Relationship Id="rId1" Type="t" Target="fonts/font1.odttf"/><Relationship Id="rId2" Type="t" Target="fonts/none.odttf"/><Relationship Id="rId3" Type="t" Target="../../secret" /></Relationships>"#;
        let file = packed(&[("word/fontTable.xml", table.as_bytes()), ("word/_rels/fontTable.xml.rels", links.as_bytes()), ("word/fonts/font1.odttf", &mixed)]);
        let got = faces(&file, |_, _| true);
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].name.as_str(), got[0].style), ("A & B", "Regular"));
        assert!(got[0].data == FACE);
        assert!(faces(b"no zip", |_, _| true).is_empty());
    }

    #[test]
    fn a_deck_gives_its_faces() {
        let eot = |flags: u32, data: &[u8]| {
            let mut head = vec![0u8; 100];
            head[0..4].copy_from_slice(&((100 + data.len()) as u32).to_le_bytes());
            head[4..8].copy_from_slice(&(data.len() as u32).to_le_bytes());
            head[12..16].copy_from_slice(&flags.to_le_bytes());
            head[34..36].copy_from_slice(&[0x4c, 0x50]);
            head.extend_from_slice(data);
            head
        };
        let mixed: Vec<u8> = FACE.iter().map(|b| b ^ 0x50).collect();
        let deck = r#"<p:presentation><p:embeddedFontLst><p:embeddedFont><p:font typeface="Mine"/><p:regular r:id="rId1"/><p:bold r:id="rId2"/><p:italic r:id="rId3"/><p:boldItalic r:id="rId4"/></p:embeddedFont></p:embeddedFontLst></p:presentation>"#;
        let links = r#"<Relationships><Relationship Id="rId1" Target="fonts/font1.fntdata"/><Relationship Id="rId2" Target="fonts/font2.fntdata"/><Relationship Id="rId3" Target="fonts/font3.fntdata"/><Relationship Id="rId4" Target="fonts/font4.fntdata"/></Relationships>"#;
        let file = packed(&[("ppt/presentation.xml", deck.as_bytes()), ("ppt/_rels/presentation.xml.rels", links.as_bytes()), ("ppt/fonts/font1.fntdata", &eot(0, FACE)), ("ppt/fonts/font2.fntdata", &eot(0x1000_0000, &mixed)), ("ppt/fonts/font3.fntdata", &eot(4, FACE)), ("ppt/fonts/font4.fntdata", include_bytes!("../tests/files/league-gothic.fntdata"))]);
        let got = faces(&file, |_, _| true);
        assert_eq!(got.iter().map(|f| (f.name.as_str(), f.style)).collect::<Vec<_>>(), [("Mine", "Regular"), ("Mine", "Bold"), ("Mine", "Bold Italic")], "one that says it is packed and is not is none");
        assert!(got[..2].iter().all(|f| f.data == FACE));
        assert_eq!(faces(&file, |name, style| name == "Mine" && style == "Bold").len(), 1, "and no other is read");
        // Unpacked, it is longer than it was.
        assert!(got[2].data.len() > 60_000);
    }
}
