//! Table styles: our style ids ↔ table style GUIDs, and `tableStyles.xml` definitions for the
//! styles we write (generated from theme accents, matching how DeckCraft draws them).

use crate::opc::NS_A;
use crate::xml::{A, El, W};
use deckcraft_model::style::ColorRef;

/// The table styles PowerPoint has of its own, by the number a file names each by, and what we call them. Every one was opened in PowerPoint, which draws a number it does not know as a plain grid. (Studio addition: upstream had nine, one of them wrong.)
const KNOWN: &[(&str, &str)] = &[
    ("{2D5ABB26-0587-4C30-8999-92F81FD0307C}", "none"),
    ("{5940675A-B579-460E-94D1-54222C63F5DA}", "grid"),
    ("{3B4B98B0-60AC-42C2-AFA5-B58CD77FA1E5}", "light1-accent1"),
    ("{0E3FDE45-AF77-4B5C-9715-49D594BDF05E}", "light1-accent2"),
    ("{C083E6E3-FA7D-4D7B-A595-EF9225AFEA82}", "light1-accent3"),
    ("{D27102A9-8310-4765-A935-A1911B00CA55}", "light1-accent4"),
    ("{5FD0F851-EC5A-4D38-B0AD-8093EC10F338}", "light1-accent5"),
    ("{68D230F3-CF80-4859-8CE7-A43EE81993B5}", "light1-accent6"),
    ("{7E9639D4-E3E2-4D34-9284-5A2195B3D0D7}", "light2-tx1"),
    ("{69012ECD-51FC-41F1-AA8D-1B2483CD663E}", "light2-accent1"),
    ("{72833802-FEF1-4C79-8D5D-14CF1EAF98D9}", "light2-accent2"),
    ("{F2DE63D5-997A-4646-A377-4702673A728D}", "light2-accent3"),
    ("{17292A2E-F333-43FB-9621-5CBBE7FDCDCB}", "light2-accent4"),
    ("{5A111915-BE36-4E01-A7E5-04B1672EAD32}", "light2-accent5"),
    ("{912C8C85-51F0-491E-9774-3900AFEF0FD7}", "light2-accent6"),
    ("{616DA210-FB5B-4158-B5E0-FEB733F419BA}", "light3-tx1"),
    ("{BC89EF96-8CEA-46FF-86C4-4CE0E7609802}", "light3-accent1"),
    ("{5DA37D80-6434-44D0-A028-1B22A696006F}", "light3-accent2"),
    ("{8799B23B-EC83-4686-B30A-512413B5E67A}", "light3-accent3"),
    ("{ED083AE6-46FA-4A59-8FB0-9F97EB10719F}", "light3-accent4"),
    ("{BDBED569-4797-4DF1-A0F4-6AAB3CD982D8}", "light3-accent5"),
    ("{E8B1032C-EA38-4F05-BA0D-38AFFFC7BED3}", "light3-accent6"),
    ("{793D81CF-94F2-401A-BA57-92F5A7B2D0C5}", "medium1-tx1"),
    ("{B301B821-A1FF-4177-AEE7-76D212191A09}", "medium1-accent1"),
    ("{9DCAF9ED-07DC-4A11-8D7F-57B35C25682E}", "medium1-accent2"),
    ("{1FECB4D8-DB02-4DC6-A0A2-4F2EBAE1DC90}", "medium1-accent3"),
    ("{1E171933-4619-4E11-9A3F-F7608DF75F80}", "medium1-accent4"),
    ("{FABFCF23-3B69-468F-B69F-88F6DE6A72F2}", "medium1-accent5"),
    ("{10A1B5D5-9B99-4C35-A422-299274C87663}", "medium1-accent6"),
    ("{073A0DAA-6AF3-43AB-8588-CEC1D06C72B9}", "medium2-tx1"),
    ("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}", "medium2-accent1"),
    ("{21E4AEA4-8DFA-4A89-87EB-49C32662AFE0}", "medium2-accent2"),
    ("{F5AB1C69-6EDB-4FF4-983F-18BD219EF322}", "medium2-accent3"),
    ("{00A15C55-8517-42AA-B614-E9B94910E393}", "medium2-accent4"),
    ("{7DF18680-E054-41AD-8BC1-D1AEF772440D}", "medium2-accent5"),
    ("{93296810-A885-4BE3-A3E7-6D5BEEA58F35}", "medium2-accent6"),
    ("{8EC20E35-A176-4012-BC5E-935CFFF8708E}", "medium3-tx1"),
    ("{6E25E649-3F16-4E02-A733-19D2CDBF48F0}", "medium3-accent1"),
    ("{85BE263C-DBD7-4A20-BB59-AAB30ACAA65A}", "medium3-accent2"),
    ("{EB344D84-9AFB-497E-A393-DC336BA19D2E}", "medium3-accent3"),
    ("{EB9631B5-78F2-41C9-869B-9F39066F8104}", "medium3-accent4"),
    ("{74C1A8A3-306A-4EB7-A6B1-4F7E0EB9C5D6}", "medium3-accent5"),
    ("{2A488322-F2BA-4B5B-9748-0D474271808F}", "medium3-accent6"),
    ("{D7AC3CCA-C797-4891-BE02-D94E43425B78}", "medium4-tx1"),
    ("{69CF1AB2-1976-4502-BF36-3FF5EA218861}", "medium4-accent1"),
    ("{8A107856-5554-42FB-B03E-39F5DBC370BA}", "medium4-accent2"),
    ("{0505E3EF-67EA-436B-97B2-0124C06EBD24}", "medium4-accent3"),
    ("{C4B1156A-380E-4F78-BDF5-A606A8083BF9}", "medium4-accent4"),
    ("{22838BEF-8BB2-4498-84A7-C5851F593DF1}", "medium4-accent5"),
    ("{16D9F66E-5EB9-4882-86FB-DCBF35E3C3E4}", "medium4-accent6"),
    ("{E8034E78-7F5D-4C2E-B375-FC64B27BC917}", "dark1-tx1"),
    ("{125E5076-3810-47DD-B79F-674D7AD40C01}", "dark1-accent1"),
    ("{37CE84F3-28C3-443E-9E96-99CF82512B78}", "dark1-accent2"),
    ("{D03447BB-5D67-496B-8E87-E561075AD55C}", "dark1-accent3"),
    ("{E929F9F4-4A8F-4326-A1B4-22849713DDAB}", "dark1-accent4"),
    ("{8FD4443E-F989-4FC4-A0C8-D5A2AF1F390B}", "dark1-accent5"),
    ("{AF606853-7671-496A-8E4F-DF71F8EC918B}", "dark1-accent6"),
    ("{5202B0CA-FC54-4496-8BCA-5EF66A818D29}", "dark2-tx1"),
    ("{0660B408-B3CF-4A94-85FC-2B1E0A45F4A2}", "dark2-accent1"),
    ("{91EBBBCC-DAD2-459C-BE2E-F6DE35CF9A28}", "dark2-accent3"),
    ("{46F890A9-2807-4EBB-B81D-B2AA78EC7F39}", "dark2-accent5"),
    ("{3C2FFA5D-87B4-456A-9821-1D502468CF0F}", "themed1-accent1"),
    ("{284E427A-3D55-4303-BF80-6455036E1DE7}", "themed1-accent2"),
    ("{69C7853C-536D-4A76-A0AE-DD22124D55A5}", "themed1-accent3"),
    ("{775DCB02-9BB8-47FD-8907-85C794F793BA}", "themed1-accent4"),
    ("{35758FB7-9AC5-4552-8A53-C91805E547FA}", "themed1-accent5"),
    ("{08FB837D-C827-4EFA-A057-4D05807E0F7C}", "themed1-accent6"),
    ("{D113A9D2-9D6B-4929-AA2D-F23B5EE8CBE7}", "themed2-accent1"),
    ("{18603FDC-E32A-4AB5-989C-0864C3EAD2B8}", "themed2-accent2"),
    ("{306799F8-075E-4A3A-A7F6-7FBC6576F1A4}", "themed2-accent3"),
    ("{E269D01E-BC32-4049-B463-5C60D7B0CCD2}", "themed2-accent4"),
    ("{327F97BB-C833-4FB7-BDE5-3F7075034690}", "themed2-accent5"),
    ("{638B1855-1B75-4FBE-930C-398BA8C253C6}", "themed2-accent6"),
];

/// GUIDs we write as built-in references (no definition needed).
const BUILTIN_WRITE: [&str; 3] = ["none", "grid", "medium2-accent1"];

fn fnv(s: &str, seed: u64) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ seed;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// A stable GUID derived from text (version-4 layout).
pub fn guid(text: &str) -> String {
    let a = fnv(text, 0x5163_7261_6674);
    let b = fnv(text, 0x7461_626c_6573);
    format!(
        "{{{:08X}-{:04X}-4{:03X}-8{:03X}-{:012X}}}",
        (a >> 32) as u32,
        (a >> 16) as u16,
        (a & 0x0fff) as u16,
        (b >> 48) as u16 & 0x0fff,
        b & 0xffff_ffff_ffff
    )
}

fn own_guid(style: &str) -> String {
    guid(&format!("deckcraft-table-style:{style}"))
}

/// Table style GUID → our style id (or the GUID itself when unknown).
pub fn style_from_guid(g: &str) -> String {
    let up = g.to_ascii_uppercase();
    if let Some((_, s)) = KNOWN.iter().find(|(k, _)| *k == up) {
        return s.to_string();
    }
    for (id, _) in deckcraft_model::table::table_styles() {
        if own_guid(&id) == up {
            return id;
        }
    }
    if g.is_empty() { "none".into() } else { g.to_string() }
}

/// GUID to write for our style id, and whether a definition must be written.
pub(crate) fn guid_for_style(style: &str) -> (String, bool) {
    if style.starts_with('{') {
        return (style.to_string(), false);
    }
    if let Some((g, _)) = KNOWN.iter().find(|(_, s)| *s == style) {
        return (g.to_string(), !BUILTIN_WRITE.contains(&style));
    }
    let known = deckcraft_model::table::table_styles().iter().any(|(id, _)| id == style);
    if known { (own_guid(style), true) } else { ("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}".into(), false) }
}

/// What a style is called in PowerPoint.
fn name_of(id: &str) -> String {
    let (family, of) = id.split_once('-').unwrap_or((id, ""));
    let at = family.find(|c: char| c.is_ascii_digit()).unwrap_or(family.len());
    let (word, n) = family.split_at(at);
    let word = match word {
        "light" => "Light",
        "medium" => "Medium",
        "dark" => "Dark",
        "themed" => "Themed",
        _ => return if id == "grid" { "No Style, Table Grid".into() } else { "No Style, No Grid".into() },
    };
    match of.strip_prefix("accent").and_then(|a| a.parse::<u32>().ok()) {
        Some(a) if family == "dark2" => format!("{word} Style {n} - Accent {a}/Accent {}", a + 1),
        Some(a) => format!("{word} Style {n} - Accent {a}"),
        None => format!("{word} Style {n}"),
    }
}

fn clr(w: &mut W, slot: &str, mods: &[(&str, i32)]) {
    if mods.is_empty() {
        w.val("a:schemeClr", slot);
        return;
    }
    w.open("a:schemeClr", A::new().a("val", slot));
    for (n, v) in mods {
        w.val(n, v);
    }
    w.close("a:schemeClr");
}

/// A color of the theme's, changed as said.
type Clr<'a> = (&'a str, &'a [(&'a str, i32)]);
/// A line of a part: its side, its color, how many eighths of a point it is, and whether it is two lines.
type Side<'a> = (&'a str, Clr<'a>, i32, bool);

fn part(w: &mut W, tag: &str, bold: bool, ink: Option<&str>, fill: Option<Clr>, sides: &[Side]) {
    w.open0(tag);
    if bold || ink.is_some() {
        w.open("a:tcTxStyle", A::new().o("b", bold.then_some("on")));
        // One with no color of its own keeps the table's.
        if let Some(ink) = ink {
            w.open("a:fontRef", A::new().a("idx", "minor"));
            w.val("a:prstClr", "black");
            w.close("a:fontRef");
            w.val("a:schemeClr", ink);
        }
        w.close("a:tcTxStyle");
    }
    w.open0("a:tcStyle");
    w.open0("a:tcBdr");
    for side in ["left", "right", "top", "bottom", "insideH", "insideV"] {
        let line = sides.iter().rev().find(|s| s.0 == side);
        // PowerPoint draws a side the whole table says nothing of in black.
        if line.is_none() && tag != "a:wholeTbl" {
            continue;
        }
        let tag = format!("a:{side}");
        w.open0(&tag);
        match line {
            Some((_, (slot, mods), eighths, double)) => {
                w.open("a:ln", A::new().a("w", eighths * 12_700 / 8).a("cmpd", if *double { "dbl" } else { "sng" }));
                w.open0("a:solidFill");
                clr(w, slot, mods);
                w.close("a:solidFill");
                w.close("a:ln");
            }
            None => {
                w.open0("a:ln");
                w.empty0("a:noFill");
                w.close("a:ln");
            }
        }
        w.close(&tag);
    }
    w.close("a:tcBdr");
    if let Some((slot, mods)) = fill {
        w.open0("a:fill");
        w.open0("a:solidFill");
        clr(w, slot, mods);
        w.close("a:solidFill");
        w.close("a:fill");
    }
    w.close("a:tcStyle");
    w.close(tag);
}

/// Writes one `a:tblStyle`: what each of PowerPoint's own families does with its color, read off its own pages. The rows it bands and the columns are the same. Parts are in the standard's order. (Studio addition: upstream's five differed from PowerPoint's.)
fn style_def(w: &mut W, id: &str) {
    let (kind, of) = id.split_once('-').unwrap_or((id, ""));
    let acc = if of.starts_with("accent") { of } else { "dk1" };
    let a: Clr = (acc, &[]);
    let dark: Clr = ("dk1", &[]);
    let white: Clr = ("lt1", &[]);
    let faint: Clr = (acc, &[("a:alpha", 20000)]);
    let pale: Clr = (acc, &[("a:tint", 20000)]);
    let mid: Clr = (acc, &[("a:tint", 40000)]);
    const THIN: i32 = 8;
    const THICK: i32 = 16;
    const BAR: i32 = 24;
    const TWO: i32 = 32;
    fn round<'a>(c: Clr<'a>, w: i32) -> Vec<Side<'a>> {
        ["left", "right", "top", "bottom"].map(|s| (s, c, w, false)).to_vec()
    }
    fn all<'a>(c: Clr<'a>, w: i32) -> Vec<Side<'a>> {
        ["left", "right", "top", "bottom", "insideH", "insideV"].map(|s| (s, c, w, false)).to_vec()
    }
    w.open("a:tblStyle", A::new().a("styleId", guid_for_style(id).0).a("styleName", name_of(id)));
    // Its two bands and its first and last columns, then its last row and its first.
    let bands = |w: &mut W, fill: Option<Clr>, sides: &[Side]| {
        part(w, "a:band1H", false, None, fill, sides);
        let across: Vec<Side> = sides.iter().map(|s| (match s.0 { "top" => "left", _ => "right" }, s.1, s.2, s.3)).collect();
        part(w, "a:band1V", false, None, fill, &across);
    };
    let columns = |w: &mut W, ink: Option<&str>, fill: Option<Clr>, inner: &[Clr]| {
        let side = |s: &'static str| -> Vec<Side> { inner.iter().map(|c| (s, *c, THICK, false)).collect() };
        part(w, "a:lastCol", true, ink, fill, &side("left"));
        part(w, "a:firstCol", true, ink, fill, &side("right"));
    };
    match kind {
        "grid" => part(w, "a:wholeTbl", false, Some("tx1"), None, &all(("tx1", &[]), THIN)),
        "light1" => {
            part(w, "a:wholeTbl", false, Some("tx1"), None, &[("top", a, THIN, false), ("bottom", a, THIN, false)]);
            bands(w, Some(faint), &[]);
            columns(w, None, None, &[]);
            part(w, "a:lastRow", true, None, Some(("lt1", &[("a:alpha", 0)])), &[("top", a, THIN, false)]);
            part(w, "a:firstRow", true, None, None, &[("bottom", a, THIN, false)]);
        }
        "light2" => {
            part(w, "a:wholeTbl", false, Some("tx1"), None, &round(a, THIN));
            bands(w, None, &[("top", a, THIN, false), ("bottom", a, THIN, false)]);
            columns(w, None, None, &[]);
            part(w, "a:lastRow", true, None, None, &[("top", a, TWO, true)]);
            part(w, "a:firstRow", true, Some("bg1"), Some(a), &[]);
        }
        "light3" => {
            part(w, "a:wholeTbl", false, Some("tx1"), None, &all(a, THIN));
            bands(w, Some(faint), &[]);
            columns(w, None, None, &[]);
            part(w, "a:lastRow", true, None, Some(("lt1", &[("a:alpha", 0)])), &[("top", a, TWO, true)]);
            part(w, "a:firstRow", true, None, None, &[("bottom", a, THICK, false)]);
        }
        "medium1" => {
            let mut lines = round(a, THIN);
            lines.push(("insideH", a, THIN, false));
            part(w, "a:wholeTbl", false, Some("dk1"), Some(white), &lines);
            bands(w, Some(pale), &[]);
            columns(w, None, None, &[]);
            part(w, "a:lastRow", true, None, Some(white), &[("top", a, TWO, true)]);
            part(w, "a:firstRow", true, Some("lt1"), Some(a), &[]);
        }
        "medium3" => {
            part(w, "a:wholeTbl", false, Some("dk1"), Some(white), &[("top", dark, THICK, false), ("bottom", dark, THICK, false)]);
            bands(w, Some(("dk1", &[("a:tint", 20000)])), &[]);
            columns(w, Some("lt1"), Some(a), &[]);
            part(w, "a:lastRow", true, Some("dk1"), Some(white), &[("top", dark, TWO, true)]);
            part(w, "a:firstRow", true, Some("lt1"), Some(a), &[("bottom", dark, THICK, false)]);
        }
        "medium4" => {
            part(w, "a:wholeTbl", false, Some("dk1"), Some(pale), &all(a, THIN));
            bands(w, Some(mid), &[]);
            columns(w, None, None, &[]);
            part(w, "a:lastRow", true, None, Some(pale), &[("top", a, THICK, false)]);
            part(w, "a:firstRow", true, None, Some(pale), &[]);
        }
        "dark1" => {
            // In black it is grays, which its white words were left on.
            let gray = acc == "dk1";
            let (body, band, side, foot): (Clr, Clr, Clr, Clr) = if gray {
                (pale, mid, (acc, &[("a:tint", 60000)]), (acc, &[("a:tint", 60000)]))
            } else {
                (a, (acc, &[("a:shade", 60000)]), (acc, &[("a:shade", 60000)]), (acc, &[("a:shade", 40000)]))
            };
            part(w, "a:wholeTbl", false, Some("lt1"), Some(body), &[]);
            bands(w, Some(band), &[]);
            columns(w, None, Some(side), &[white]);
            part(w, "a:lastRow", true, None, Some(foot), &[("top", white, THICK, false)]);
            part(w, "a:firstRow", true, None, Some(dark), &[("bottom", white, THICK, false)]);
        }
        "dark2" => {
            let head = match acc {
                "accent1" => "accent2",
                "accent3" => "accent4",
                "accent5" => "accent6",
                a => a,
            };
            part(w, "a:wholeTbl", false, Some("dk1"), Some(pale), &[]);
            bands(w, Some(mid), &[]);
            columns(w, None, None, &[]);
            part(w, "a:lastRow", true, None, Some(pale), &[("top", dark, TWO, true)]);
            part(w, "a:firstRow", true, Some("lt1"), Some((head, &[])), &[]);
        }
        "themed1" => {
            part(w, "a:wholeTbl", false, Some("dk1"), Some(a), &all(a, THIN));
            columns(w, None, None, &[]);
            part(w, "a:lastRow", true, None, None, &[]);
            part(w, "a:firstRow", true, Some("lt1"), Some(a), &[("bottom", white, THIN, false)]);
        }
        "themed2" => {
            part(w, "a:wholeTbl", false, Some("lt1"), Some(a), &[]);
            bands(w, Some((acc, &[("a:tint", 75000)])), &[]);
            columns(w, None, None, &[white]);
            part(w, "a:lastRow", true, None, None, &[("top", white, THIN, false)]);
            part(w, "a:firstRow", true, None, None, &[("bottom", white, BAR, false)]);
        }
        _ => {
            // medium2
            part(w, "a:wholeTbl", false, Some("dk1"), Some(pale), &all(white, THIN));
            bands(w, Some(mid), &[]);
            columns(w, Some("lt1"), Some(a), &[]);
            part(w, "a:lastRow", true, Some("lt1"), Some(a), &[("top", white, BAR, false)]);
            part(w, "a:firstRow", true, Some("lt1"), Some(a), &[("bottom", white, BAR, false)]);
        }
    }
    w.close("a:tblStyle");
}

/// One side of a part of a table: no line at all, or one of this color, this wide in points and double or not.
#[derive(Clone, Debug, PartialEq)]
pub enum Edge {
    None,
    Line { color: ColorRef, width: f64, double: bool },
}

/// What one part of a table's style says.
#[derive(Clone, Debug, Default)]
pub struct Part {
    pub fill: Option<ColorRef>,
    pub ink: Option<ColorRef>,
    pub bold: Option<bool>,
    /// Left, right, top, bottom, between its rows, between its columns.
    pub sides: [Option<Edge>; 6],
}

/// The parts of a style, the later ones over the earlier.
#[derive(Clone, Debug, Default)]
pub struct Look {
    pub parts: [Part; 9],
}

/// The parts' places in a `Look`.
pub const PARTS: [&str; 9] = ["wholeTbl", "band1H", "band2H", "band1V", "band2V", "lastCol", "firstCol", "lastRow", "firstRow"];

fn look_from(style: &El) -> Look {
    let mut look = Look::default();
    for (name, to) in PARTS.iter().zip(&mut look.parts) {
        let Some(p) = style.child(name) else { continue };
        if let Some(t) = p.child("tcTxStyle") {
            to.bold = t.attr("b").and_then(|b| match b { "on" => Some(true), "off" => Some(false), _ => None });
            to.ink = crate::read::dml::color(t);
        }
        let Some(cell) = p.child("tcStyle") else { continue };
        // A fill of the theme's is known by its color.
        to.fill = match cell.child("fill") {
            Some(f) => f.elements().find_map(|f| match f.local() {
                "solidFill" => crate::read::dml::color(f),
                "gradFill" => f.child("gsLst").and_then(|l| l.elements().next()).and_then(crate::read::dml::color),
                _ => None,
            }),
            None => cell.child("fillRef").and_then(crate::read::dml::color),
        };
        let Some(b) = cell.child("tcBdr") else { continue };
        for (side, to) in ["left", "right", "top", "bottom", "insideH", "insideV"].iter().zip(&mut to.sides) {
            let Some(s) = b.child(side) else { continue };
            *to = Some(match (s.child("ln"), s.child("lnRef")) {
                (Some(l), _) => match l.child("solidFill").and_then(crate::read::dml::color) {
                    Some(color) => Edge::Line { color, width: l.f64("w").map_or(1.0, |w| w / 12_700.0).clamp(0.0, 100.0), double: l.attr("cmpd") == Some("dbl") },
                    None => Edge::None,
                },
                (None, Some(r)) if r.attr("idx") != Some("0") => crate::read::dml::color(r).map_or(Edge::None, |color| Edge::Line { color, width: 1.0, double: false }),
                _ => Edge::None,
            });
        }
    }
    look
}

type Looks = std::sync::Mutex<std::collections::HashMap<String, std::sync::Arc<Look>>>;

fn looks() -> &'static Looks {
    static LOOKS: std::sync::OnceLock<Looks> = std::sync::OnceLock::new();
    LOOKS.get_or_init(Default::default)
}

/// Learns the styles a file has of its own, which its tables name by number. (Studio addition.)
pub(crate) fn learn(xml: &[u8]) {
    let Ok(doc) = crate::xml::parse(xml) else { return };
    let mut all = looks().lock().unwrap_or_else(|e| e.into_inner());
    for st in doc.root.children_named("tblStyle").take(500) {
        let Some(id) = st.attr("styleId") else { continue };
        if style_from_guid(id).starts_with('{') && all.len() < 5_000 {
            all.insert(id.to_ascii_uppercase(), std::sync::Arc::new(look_from(st)));
        }
    }
}

/// How a style looks, by our name for it or by its number. One nobody knows is a plain grid, as in PowerPoint. (Studio addition.)
pub fn look(style: &str) -> std::sync::Arc<Look> {
    let key = if style.starts_with('{') { style.to_ascii_uppercase() } else { style.to_string() };
    let mut all = looks().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(l) = all.get(&key) {
        return l.clone();
    }
    let name = if key.starts_with('{') { "grid" } else { style };
    let made = if name == "none" {
        Look::default()
    } else {
        let mut w = W::new();
        w.open("a:tblStyleLst", A::new().a("xmlns:a", NS_A));
        style_def(&mut w, name);
        w.close("a:tblStyleLst");
        crate::xml::parse(&w.finish()).ok().and_then(|d| d.root.child("tblStyle").map(look_from)).unwrap_or_default()
    };
    let made = std::sync::Arc::new(made);
    // A number not known yet may be, once its file is read.
    if !key.starts_with('{') && all.len() < 5_000 {
        all.insert(key, made.clone());
    }
    made
}

/// `ppt/tableStyles.xml` with definitions for the styles in `used`.
pub(crate) fn table_styles_xml(used: &[String]) -> Vec<u8> {
    let mut w = W::new();
    w.open("a:tblStyleLst", A::new().a("xmlns:a", NS_A).a("def", "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"));
    let mut done: Vec<&str> = vec![];
    for s in used {
        if done.contains(&s.as_str()) {
            continue;
        }
        done.push(s);
        let (_, define) = guid_for_style(s);
        if !define {
            continue;
        }
        style_def(&mut w, s);
    }
    w.close("a:tblStyleLst");
    w.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_parts_follow_schema_order() {
        const ORDER: [&str; 14] = [
            "tblBg", "wholeTbl", "band1H", "band2H", "band1V", "band2V", "lastCol", "firstCol", "lastRow", "seCell", "swCell", "firstRow", "neCell",
            "nwCell",
        ];
        let used: Vec<String> = deckcraft_model::table::table_styles().into_iter().map(|(id, _)| id).collect();
        let d = crate::xml::parse(&table_styles_xml(&used)).unwrap();
        let mut n = 0;
        for st in d.root.children_named("tblStyle") {
            n += 1;
            let pos: Vec<usize> = st.elements().map(|e| ORDER.iter().position(|o| *o == e.local()).unwrap()).collect();
            assert!(pos.windows(2).all(|w| w[0] < w[1]), "{:?}: {pos:?}", st.attr("styleName"));
        }
        assert!(n > 30);
    }

    #[test]
    fn guids_round_trip() {
        for (id, _) in deckcraft_model::table::table_styles() {
            let (g, _) = guid_for_style(&id);
            assert_eq!(style_from_guid(&g), id, "{id} via {g}");
            assert_eq!(g.len(), 38);
        }
        assert_eq!(style_from_guid("{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"), "medium2-accent1");
        assert_eq!(style_from_guid("{ABCDEF00-0000-0000-0000-000000000000}"), "{ABCDEF00-0000-0000-0000-000000000000}");
    }

    #[test]
    fn a_style_is_drawn_as_powerpoint_draws_it() {
        let medium = look("medium2-accent1");
        let [whole, band, .., first_row] = &medium.parts else { unreachable!() };
        assert!(whole.fill.is_some() && band.fill.is_some() && first_row.fill.is_some());
        assert_eq!((whole.bold, first_row.bold), (None, Some(true)));
        // One it does not know is a plain grid, with nothing filled.
        let own = look("{ABCDEF00-0000-0000-0000-000000000000}");
        assert!(own.parts.iter().all(|p| p.fill.is_none()));
        assert!(own.parts[0].sides.iter().all(|s| matches!(s, Some(Edge::Line { .. }))));
        assert!(look("none").parts.iter().all(|p| p.fill.is_none() && p.sides.iter().all(Option::is_none)));
    }
}
