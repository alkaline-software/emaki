//! What Word, Excel and PowerPoint share and each takes in: icons put in a
//! document, equations in a box of words, diagrams, a picture's background
//! taken out, a thesaurus, a check of who can read a file, and models in
//! three dimensions. `docs/parts.md` says how a host takes each in.
//!
//! None of it knows a kind of document. What it makes is a `Piece`: the XML
//! of the thing as it stands in a drawing, the parts of the package it
//! names, and a picture of it to show. The host puts the parts in its
//! package, says what each is called there (`Piece::tied`), and keeps the
//! XML as it is.

pub mod access;
pub mod card;
pub mod cutout;
pub mod diagram;
pub mod draw;
pub mod equation;
pub mod icons;
pub mod model3d;
pub mod sample;
pub mod screen;
pub mod spell;
pub mod sys;
pub mod take;
pub mod thesaurus;
pub mod translate;
/// The tree a deck's own parts are read in (`deck/xml.rs`): an element is written back as it was read.
#[path = "../deck/xml.rs"]
#[allow(dead_code)]
pub mod xml;

use std::sync::Arc;

use gpui::{rgb, Hsla};

/// The names of the drawing a piece is put in: the prefix its elements have,
/// which the host's own part declares with `a` and `r`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Home {
    /// `p:`, a slide.
    Slide,
    /// `xdr:`, a sheet's drawing.
    Sheet,
    /// `pic:`, inside a page's `wp:inline` or `wp:anchor`, which is the
    /// host's: the piece is the `a:graphic` in it.
    Page,
}

impl Home {
    pub(crate) fn prefix(self) -> &'static str {
        match self {
            Home::Slide => "p",
            Home::Sheet => "xdr",
            Home::Page => "pic",
        }
    }
}

/// Where a piece stands and what it is called.
#[derive(Clone, Debug)]
pub struct Frame {
    pub home: Home,
    /// Its number among the shapes of the slide, the sheet or the document.
    pub id: u32,
    pub name: String,
    /// What it shows, for who cannot see it.
    pub alt: String,
    /// Its box in points, from the corner of the slide or the sheet.
    pub at: (f32, f32),
    pub size: (f32, f32),
}

/// A part of the package a piece names.
#[derive(Clone, Debug)]
pub struct Part {
    /// The id the piece's XML has for it now; `Piece::tied` gives it the package's.
    pub id: String,
    /// The type of its relationship, from the slide, the drawing or the document.
    pub rel: &'static str,
    /// Its content type: an `Override`, or a `Default` for a picture.
    pub kind: &'static str,
    /// Its folder, and its name before the number the host gives it: `media`, `image`.
    pub folder: &'static str,
    pub stem: &'static str,
    pub ext: &'static str,
    pub bytes: Arc<Vec<u8>>,
    /// The parts this one names itself, by the ids it has for them: they
    /// are related to it and no other, and keep their ids.
    pub own: Vec<Part>,
}

/// A thing made, to be put in a document.
#[derive(Clone, Debug)]
pub struct Piece {
    pub xml: String,
    pub parts: Vec<Part>,
    /// The whole of it as a PNG, to be shown where the host draws no such thing.
    pub picture: Arc<Vec<u8>>,
    /// Its size in points.
    pub size: (f32, f32),
    /// On a page alone, what stands in the `mc:Fallback` of the run whose
    /// `mc:Choice` has the piece, in a `w:drawing` of its own: for a thing
    /// older readers know none of. A slide's and a sheet's have it in them.
    pub fallback: Option<String>,
}

impl Piece {
    /// The piece with each part's id as the package has it, in its own XML
    /// and in the parts that name one another.
    pub fn tied(mut self, mut id: impl FnMut(&Part) -> String) -> Piece {
        let ids: Vec<(String, String)> = self.parts.iter().map(|p| (format!("\"{}\"", p.id), format!("\"{}\"", id(p)))).collect();
        let tie = |text: &str| ids.iter().fold(text.to_string(), |t, (was, is)| t.replace(was, is));
        self.xml = tie(&self.xml);
        self.fallback = self.fallback.as_deref().map(tie);
        for (part, (_, is)) in self.parts.iter_mut().zip(&ids) {
            part.id = is.trim_matches('"').into();
            if part.ext == "xml" {
                part.bytes = Arc::new(tie(&String::from_utf8_lossy(&part.bytes)).into_bytes());
            }
        }
        self
    }
}

/// The ids a piece has before it is in a package: no file has one like them.
pub(crate) fn part_id(n: usize) -> String {
    format!("rIdPart{n}")
}

/// The keys these have where a window has the same for something else: they go among a product's own (`cx.bind_keys`).
pub fn key_bindings() -> Vec<gpui::KeyBinding> {
    let mut keys = equation::key_bindings();
    keys.extend(spell::key_bindings());
    keys.extend(translate::key_bindings());
    keys
}

/// A length in points as a drawing says it.
pub fn emu(points: f32) -> i64 {
    (f64::from(points) * 12700.).round() as i64
}

pub(crate) const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub(crate) const REL_IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
pub(crate) const NS_A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

pub(crate) fn picture_part(n: usize, ext: &'static str, bytes: Arc<Vec<u8>>) -> Part {
    let kind = match ext {
        "svg" => "image/svg+xml",
        "wdp" => "image/vnd.ms-photo",
        "jpeg" => "image/jpeg",
        _ => "image/png",
    };
    Part { id: part_id(n), rel: REL_IMAGE, kind, folder: "media", stem: "image", ext, bytes, own: Vec::new() }
}

/// A color as a document has it: one of its theme's, made lighter or darker, or one of its own.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Paint {
    /// A slot of the theme by its place in `Theme::colors`, and its light
    /// and dark: how much of its lightness it keeps and how much is added, in
    /// thousandths of a percent.
    Theme { slot: u8, keeps: u32, adds: u32 },
    Rgb(u32),
}

/// The names of a theme's slots, in the order of its part.
pub const SLOTS: [&str; 12] = ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];

impl Paint {
    pub const fn slot(slot: u8) -> Self {
        Paint::Theme { slot, keeps: 100_000, adds: 0 }
    }

    /// The color as `RRGGBB` in a theme.
    pub fn rgb(self, theme: &Theme) -> u32 {
        match self {
            Paint::Rgb(c) => c,
            Paint::Theme { slot, keeps, adds } => {
                let c = theme.colors[usize::from(slot.min(11))];
                if (keeps, adds) == (100_000, 0) {
                    return c;
                }
                let mut hsl = Hsla::from(rgb(c));
                hsl.l = (hsl.l * keeps as f32 / 100_000. + adds as f32 / 100_000.).clamp(0., 1.);
                let c = gpui::Rgba::from(hsl);
                let byte = |v: f32| (v * 255.).round() as u32;
                byte(c.r) << 16 | byte(c.g) << 8 | byte(c.b)
            }
        }
    }

    /// Its element in a drawing.
    pub fn xml(self) -> String {
        match self {
            Paint::Rgb(c) => format!("<a:srgbClr val=\"{c:06X}\"/>"),
            Paint::Theme { slot, keeps, adds } => {
                let name = match slot {
                    0 => "tx1",
                    1 => "bg1",
                    2 => "tx2",
                    3 => "bg2",
                    s => SLOTS[usize::from(s.min(11))],
                };
                if (keeps, adds) == (100_000, 0) {
                    return format!("<a:schemeClr val=\"{name}\"/>");
                }
                let add = if adds > 0 { format!("<a:lumOff val=\"{adds}\"/>") } else { String::new() };
                format!("<a:schemeClr val=\"{name}\"><a:lumMod val=\"{keeps}\"/>{add}</a:schemeClr>")
            }
        }
    }
}

/// The palette a tool drops for one of these colors (`office_ui::Card::Colors`): a document's own ten, each lighter and darker as Office has them, and the standard ones. `chosen` is what is so now.
pub fn palette(theme: &Theme, chosen: Option<Paint>, none: Option<crate::office_ui::Row>) -> crate::office_ui::Colors {
    use crate::office_ui::{Colors, Swatch};
    // Lighter by 80, 60 and 40 parts, darker by 25 and 50; what is very dark or light already goes the other way.
    let shades = |slot: u8| -> [(u32, u32); 5] {
        let l = Hsla::from(rgb(theme.colors[usize::from(slot)])).l;
        match l {
            l if l > 0.8 => [(95_000, 0), (85_000, 0), (75_000, 0), (65_000, 0), (50_000, 0)],
            l if l < 0.2 => [(50_000, 50_000), (65_000, 35_000), (75_000, 25_000), (85_000, 15_000), (95_000, 5_000)],
            _ => [(20_000, 80_000), (40_000, 60_000), (60_000, 40_000), (75_000, 0), (50_000, 0)],
        }
    };
    let one = |paint: Paint| Swatch { key: key(paint).into(), color: rgb(paint.rgb(theme)).into() };
    // White and black first, as Office's palette has them.
    let columns = [1u8, 0, 3, 2, 4, 5, 6, 7, 8, 9].map(|slot| std::iter::once(one(Paint::slot(slot))).chain(shades(slot).map(|(keeps, adds)| one(Paint::Theme { slot, keeps, adds }))).collect());
    Colors { theme: columns.into(), standard: Colors::standard(), none, chosen: chosen.map(|c| key(c).into()), more: Vec::new() }
}

/// A color's key in the palette, and the color of a key: none for the choice of no color.
pub fn key(paint: Paint) -> String {
    match paint {
        Paint::Rgb(c) => format!("#{c:06X}"),
        Paint::Theme { slot, keeps, adds } => format!("{slot},{keeps},{adds}"),
    }
}

pub fn painted(key: &str) -> Option<Paint> {
    if let Some(hex) = key.strip_prefix('#') {
        return u32::from_str_radix(hex, 16).ok().map(Paint::Rgb);
    }
    let of: Vec<u32> = key.split(',').filter_map(|v| v.parse().ok()).collect();
    match of[..] {
        [slot, keeps, adds] if slot < 12 => Some(Paint::Theme { slot: slot as u8, keeps, adds }),
        _ => None,
    }
}

/// The colors and faces of the document a thing is put in.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// `RRGGBB`, in the order of `SLOTS`.
    pub colors: [u32; 12],
    /// The face of its headings and of its words.
    pub heads: String,
    pub words: String,
}

impl Default for Theme {
    /// Office's own since 2023.
    fn default() -> Self {
        Theme { colors: [0x000000, 0xFFFFFF, 0x0E2841, 0xE8E8E8, 0x156082, 0xE97132, 0x196B24, 0x0F9ED5, 0xA02B93, 0x4EA72E, 0x467886, 0x96607D], heads: "Aptos Display".into(), words: "Aptos".into() }
    }
}

/// The frame of a picture round its `a:blip`: `blip` is what is in
/// `blipFill` before the stretch, and `extra` in `cNvPr`.
pub(crate) fn pic(frame: &Frame, blip: &str, extra: &str) -> String {
    let n = frame.home.prefix();
    let Frame { id, at, size, .. } = frame;
    let (name, alt) = (xml::escape(&frame.name), xml::escape(&frame.alt));
    let own = if extra.is_empty() { format!("<{n}:cNvPr id=\"{id}\" name=\"{name}\" descr=\"{alt}\"/>") } else { format!("<{n}:cNvPr id=\"{id}\" name=\"{name}\" descr=\"{alt}\">{extra}</{n}:cNvPr>") };
    let slide = if frame.home == Home::Slide { "<p:nvPr/>" } else { "" };
    // On a page the box has the place, and the picture stands at its corner.
    let at = if frame.home == Home::Page { (0., 0.) } else { *at };
    let head = if frame.home == Home::Page { format!("<pic:pic xmlns:pic=\"{}\">", PICTURE) } else { format!("<{n}:pic>") };
    let made = format!(
        "{head}<{n}:nvPicPr>{own}<{n}:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></{n}:cNvPicPr>{slide}</{n}:nvPicPr><{n}:blipFill>{blip}<a:stretch><a:fillRect/></a:stretch></{n}:blipFill><{n}:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></{n}:spPr></{n}:pic>",
        emu(at.0),
        emu(at.1),
        emu(size.0),
        emu(size.1)
    );
    if frame.home == Home::Page { graphic(PICTURE, &made) } else { made }
}

pub(crate) const PICTURE: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";

/// What a page's box holds: `inner` is a thing of the kind `uri` names.
pub(crate) fn graphic(uri: &str, inner: &str) -> String {
    format!("<a:graphic xmlns:a=\"{NS_A}\"><a:graphicData uri=\"{uri}\">{inner}</a:graphicData></a:graphic>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_is_tied_to_the_names_of_its_package() {
        let part = |n: usize, ext, text: &str| Part { id: part_id(n), rel: REL_IMAGE, kind: "", folder: "media", stem: "image", ext, bytes: Arc::new(text.as_bytes().to_vec()), own: Vec::new() };
        let piece = Piece { xml: "<a r:embed=\"rIdPart1\"/><b r:embed=\"rIdPart2\"/>".into(), parts: vec![part(1, "png", "x"), part(2, "xml", "<c relId=\"rIdPart1\"/>")], picture: Default::default(), size: (1., 1.), fallback: None };
        let mut n = 6;
        let tied = piece.tied(|_| {
            n += 1;
            format!("rId{n}")
        });
        assert_eq!(tied.xml, "<a r:embed=\"rId7\"/><b r:embed=\"rId8\"/>");
        assert_eq!(**tied.parts[1].bytes, *b"<c relId=\"rId7\"/>");
    }

    #[test]
    fn a_theme_color_is_made_lighter_as_office_makes_it() {
        // Accent 1, Lighter 60% of the theme of 2013.
        let mut theme = Theme::default();
        theme.colors[4] = 0x5B9BD5;
        let c = Paint::Theme { slot: 4, keeps: 40_000, adds: 60_000 }.rgb(&theme);
        assert_eq!(format!("{c:06X}"), "BDD7EE");
    }
}
