//! A drawing in a file of Office's: the object round its InkML part, for each of the three, as Office writes it. The strokes are for a program that knows ink (`mc:Choice`), and a picture of them for one that does not (`mc:Fallback`).
//!
//! Each is a piece of markup that says its own namespaces, so it can be put anywhere a drawing goes. The host makes the two parts and their relationships and gives their names.

use std::fmt::Write as _;
use std::ops::Range;

use super::inkml::{self, extent};
use super::paint;
use super::stroke::{Drawing, Frame, Spot};

/// The relationship an ink part hangs by, and what kind of part it is. Office's place for them is `ink/ink1.xml` in the folder of the application (`word/`, `xl/`, `ppt/`).
pub const INK_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml";
pub const INK_TYPE: &str = "application/inkml+xml";
/// The same for the picture, a PNG in `media/`.
pub const PICTURE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";

const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const W14: &str = "http://schemas.microsoft.com/office/word/2010/wordml";
const WPI: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingInk";
const V: &str = "urn:schemas-microsoft-com:vml";
const O: &str = "urn:schemas-microsoft-com:office:office";
const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const P14: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";
const XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const XDR14: &str = "http://schemas.microsoft.com/office/excel/2010/spreadsheetDrawing";

/// Pixels of the picture to a point: sharp on a dense screen at twice its size, and on paper.
const FINE: f64 = 4.;
const EMU: f64 = 12700.;

/// What a drawing is in a file, before its object is made.
#[derive(Clone, PartialEq, Debug)]
pub struct Written {
    /// The ink part's text.
    pub inkml: String,
    /// The picture's PNG.
    pub picture: Vec<u8>,
    /// Where the object stands on its page, and where the picture does: the one ends at the strokes' points, the other at their ink.
    pub frame: Frame,
    pub shows: Frame,
}

/// A drawing as a file has it, none for one with no strokes. Slow enough for a large one to be done off the main thread.
pub fn written(d: &Drawing) -> Option<Written> {
    let (picture, shows) = paint::picture(&d.strokes, FINE)?;
    Some(Written { inkml: inkml::write(d), picture: paint::png(&picture), frame: d.frame(), shows })
}

/// What the host calls an object and its two parts.
#[derive(Clone, Copy, Debug)]
pub struct Named<'a> {
    /// The object's number, its own in the file.
    pub id: u32,
    /// "Ink 3".
    pub name: &'a str,
    /// The relationships' ids.
    pub ink: &'a str,
    pub picture: &'a str,
}

/// Where a drawing stands in a document of Word's.
#[derive(Clone, Copy, Debug)]
pub struct Stands<'a> {
    /// What it is measured from, across and down: `page`, `margin`, `column`, `paragraph`.
    pub from: (&'a str, &'a str),
    /// Where on the page that is.
    pub origin: Spot,
    /// Its place among the objects over one another (`relativeHeight`).
    pub order: u32,
    pub behind: bool,
}

impl Default for Stands<'_> {
    fn default() -> Self {
        Stands { from: ("page", "page"), origin: [0.; 2], order: 251_659_264, behind: false }
    }
}

fn emu(v: f64) -> i64 {
    (v * EMU).round() as i64
}

fn said(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn off_ext(at: Spot, size: (i64, i64)) -> String {
    format!("<a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/>", emu(at[0]), emu(at[1]), size.0, size.1)
}

fn picture_box(w: &Written) -> String {
    off_ext([w.shows.x0, w.shows.y0], (emu(w.shows.wide()), emu(w.shows.tall())))
}

/// A number of its own for an object, as Office gives one to each.
fn creation() -> String {
    use std::hash::{BuildHasher as _, Hasher as _};
    let one = || std::collections::hash_map::RandomState::new().build_hasher().finish();
    let (a, b) = (one(), one());
    let id = format!("{{{:08X}-{:04X}-4{:03X}-{:04X}-{:012X}}}", a >> 32, a >> 16 & 0xFFFF, a & 0xFFF, b >> 48 & 0x3FFF | 0x8000, b & 0xFFFF_FFFF_FFFF);
    format!("<a:extLst><a:ext uri=\"{{FF2B5EF4-FFF2-40B4-BE49-F238E27FC236}}\"><a16:creationId xmlns:a16=\"http://schemas.microsoft.com/office/drawing/2014/main\" id=\"{id}\"/></a:ext></a:extLst>")
}

/// How far a drawing's ink goes past its box, which text that goes round it leaves room for.
fn effect(w: &Written) -> String {
    let one = |v: f64| emu(v.max(0.) + 1.5).max(38100);
    format!("l=\"{}\" t=\"{}\" r=\"{}\" b=\"{}\"", one(w.frame.x0 - w.shows.x0), one(w.frame.y0 - w.shows.y0), one(w.shows.x1 - w.frame.x1), one(w.shows.y1 - w.frame.y1))
}

/// The drawing in a run of Word's (`w:r`), floating over the text.
pub fn word(w: &Written, n: Named, at: Stands) -> String {
    let (cx, cy) = extent(&w.frame);
    let from = |v: f64, k: usize| emu(v - at.origin[k]);
    let (id, name, ink, picture) = (n.id, said(n.name), said(n.ink), said(n.picture));
    let pt = |v: f64| format!("{}", (v * 100.).round() / 100.);
    let relative = |s: &str| match s {
        "column" | "paragraph" => "text",
        "margin" => "margin",
        _ => "page",
    };
    let mut out = format!("<mc:AlternateContent xmlns:mc=\"{MC}\" xmlns:w=\"{W}\"><mc:Choice xmlns:wpi=\"{WPI}\" Requires=\"wpi\"><w:drawing>");
    let _ = write!(
        out,
        "<wp:anchor xmlns:wp=\"{WP}\" distT=\"0\" distB=\"0\" distL=\"114300\" distR=\"114300\" simplePos=\"0\" relativeHeight=\"{}\" behindDoc=\"{}\" locked=\"0\" layoutInCell=\"1\" allowOverlap=\"1\"><wp:simplePos x=\"0\" y=\"0\"/><wp:positionH relativeFrom=\"{}\"><wp:posOffset>{}</wp:posOffset></wp:positionH><wp:positionV relativeFrom=\"{}\"><wp:posOffset>{}</wp:posOffset></wp:positionV><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:effectExtent {}/><wp:wrapNone/><wp:docPr id=\"{id}\" name=\"{name}\"/><wp:cNvGraphicFramePr/>",
        at.order,
        at.behind as u8,
        said(at.from.0),
        from(w.frame.x0, 0),
        said(at.from.1),
        from(w.frame.y0, 1),
        effect(w),
    );
    let _ = write!(
        out,
        "<a:graphic xmlns:a=\"{A}\"><a:graphicData uri=\"{WPI}\"><w14:contentPart xmlns:w14=\"{W14}\" xmlns:r=\"{R}\" bwMode=\"auto\" r:id=\"{ink}\"><w14:nvContentPartPr><w14:cNvContentPartPr/></w14:nvContentPartPr><w14:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></w14:xfrm></w14:contentPart></a:graphicData></a:graphic></wp:anchor></w:drawing></mc:Choice>"
    );
    // The picture as VML, which is what Word's own fallback is: read by all that came before ink was.
    const FORMULAS: [&str; 12] = ["if lineDrawn pixelLineWidth 0", "sum @0 1 0", "sum 0 0 @1", "prod @2 1 2", "prod @3 21600 pixelWidth", "prod @3 21600 pixelHeight", "sum @0 0 1", "prod @6 1 2", "prod @7 21600 pixelWidth", "sum @8 21600 0", "prod @7 21600 pixelHeight", "sum @10 21600 0"];
    let formulas: String = FORMULAS.iter().map(|f| format!("<v:f eqn=\"{f}\"/>")).collect();
    let _ = write!(
        out,
        "<mc:Fallback><w:pict xmlns:v=\"{V}\" xmlns:o=\"{O}\"><v:shapetype id=\"_x0000_t75\" coordsize=\"21600,21600\" o:spt=\"75\" o:preferrelative=\"t\" path=\"m@4@5l@4@11@9@11@9@5xe\" filled=\"f\" stroked=\"f\"><v:stroke joinstyle=\"miter\"/><v:formulas>{formulas}</v:formulas><v:path o:extrusionok=\"f\" gradientshapeok=\"t\" o:connecttype=\"rect\"/><o:lock v:ext=\"edit\" aspectratio=\"t\"/></v:shapetype>"
    );
    let _ = write!(
        out,
        "<v:shape id=\"{name}\" o:spid=\"_x0000_s{}\" type=\"#_x0000_t75\" style=\"position:absolute;margin-left:{}pt;margin-top:{}pt;width:{}pt;height:{}pt;z-index:{};visibility:visible;mso-wrap-style:square;mso-wrap-distance-left:9pt;mso-wrap-distance-top:0;mso-wrap-distance-right:9pt;mso-wrap-distance-bottom:0;mso-position-horizontal:absolute;mso-position-horizontal-relative:{};mso-position-vertical:absolute;mso-position-vertical-relative:{}\"><v:imagedata xmlns:r=\"{R}\" r:id=\"{picture}\" o:title=\"\"/></v:shape></w:pict></mc:Fallback></mc:AlternateContent>",
        1025 + n.id % 1000,
        pt(w.shows.x0 - at.origin[0]),
        pt(w.shows.y0 - at.origin[1]),
        pt(w.shows.wide()),
        pt(w.shows.tall()),
        if at.behind { -(at.order as i64) } else { at.order as i64 },
        relative(at.from.0),
        relative(at.from.1),
    );
    out
}

/// The drawing among a slide's shapes (`p:spTree`).
pub fn slide(w: &Written, n: Named) -> String {
    let (id, name, ink, picture, made) = (n.id, said(n.name), said(n.ink), said(n.picture), creation());
    format!(
        "<mc:AlternateContent xmlns:mc=\"{MC}\" xmlns:a=\"{A}\" xmlns:r=\"{R}\" xmlns:p=\"{P}\"><mc:Choice xmlns:p14=\"{P14}\" Requires=\"p14\"><p:contentPart p14:bwMode=\"auto\" r:id=\"{ink}\"><p14:nvContentPartPr><p14:cNvPr id=\"{id}\" name=\"{name}\">{made}</p14:cNvPr><p14:cNvContentPartPr/><p14:nvPr/></p14:nvContentPartPr><p14:xfrm>{}</p14:xfrm></p:contentPart></mc:Choice><mc:Fallback><p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"{name}\">{made}</p:cNvPr><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"{picture}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm>{}</a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic></mc:Fallback></mc:AlternateContent>",
        off_ext([w.frame.x0, w.frame.y0], extent(&w.frame)),
        picture_box(w),
    )
}

/// The drawing in an anchor of a sheet's: what stands between its `xdr:to` and its `xdr:clientData`. The anchor's cells are the host's to say, by `Written::frame`.
pub fn sheet(w: &Written, n: Named) -> String {
    let (id, name, ink, picture, made) = (n.id, said(n.name), said(n.ink), said(n.picture), creation());
    format!(
        "<mc:AlternateContent xmlns:mc=\"{MC}\" xmlns:a=\"{A}\" xmlns:xdr=\"{XDR}\"><mc:Choice xmlns:xdr14=\"{XDR14}\" Requires=\"xdr14\"><xdr:contentPart xmlns:r=\"{R}\" r:id=\"{ink}\"><xdr14:nvContentPartPr><xdr14:cNvPr id=\"{id}\" name=\"{name}\">{made}</xdr14:cNvPr><xdr14:cNvContentPartPr/></xdr14:nvContentPartPr><xdr14:nvPr macro=\"\"/><xdr14:xfrm>{}</xdr14:xfrm></xdr:contentPart></mc:Choice><mc:Fallback><xdr:pic><xdr:nvPicPr><xdr:cNvPr id=\"{id}\" name=\"{name}\">{made}</xdr:cNvPr><xdr:cNvPicPr/></xdr:nvPicPr><xdr:blipFill><a:blip xmlns:r=\"{R}\" r:embed=\"{picture}\"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:xfrm>{}</a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic></mc:Fallback></mc:AlternateContent>",
        off_ext([w.frame.x0, w.frame.y0], extent(&w.frame)),
        picture_box(w),
    )
}

// -- read -----------------------------------------------------------------------------

/// An ink object found in a file's markup.
#[derive(Clone, PartialEq, Debug)]
pub struct Held {
    /// Where in the text it stands: the whole `mc:AlternateContent`, or the object alone where there is none round it.
    pub range: Range<usize>,
    pub id: Option<u32>,
    pub name: String,
    /// The relationships of its two parts.
    pub ink: String,
    pub picture: Option<String>,
    /// Its box, in points. From the slide's or the sheet's corner; in Word its size alone, for where it stands is said by the anchor and the text it is in.
    pub frame: Frame,
}

/// The text with every name it may have declared, for a piece cut from a file, and how much was put before it.
fn whole(xml: &str) -> (String, usize) {
    let mut head = String::from("<x");
    for (pre, ns) in [("mc", MC), ("a", A), ("r", R), ("w", W), ("wp", WP), ("w14", W14), ("wpi", WPI), ("v", V), ("o", O), ("p", P), ("p14", P14), ("xdr", XDR), ("xdr14", XDR14), ("wp14", "http://schemas.microsoft.com/office/word/2010/wordprocessingDrawing"), ("w10", "urn:schemas-microsoft-com:office:word"), ("a14", "http://schemas.microsoft.com/office/drawing/2010/main"), ("a16", "http://schemas.microsoft.com/office/drawing/2014/main")] {
        let _ = write!(head, " xmlns:{pre}=\"{ns}\"");
    }
    head.push('>');
    let at = head.len();
    (format!("{head}{xml}</x>"), at)
}

/// Every ink object in a part of a file (a document, a slide, a sheet's drawing) or a piece of one.
pub fn held(xml: &str) -> Vec<Held> {
    if !xml.contains("contentPart") {
        return Vec::new();
    }
    if let Ok(doc) = roxmltree::Document::parse(xml) {
        return held_in(&doc, 0);
    }
    let (text, at) = whole(xml);
    roxmltree::Document::parse(&text).map(|doc| held_in(&doc, at)).unwrap_or_default()
}

fn held_in(doc: &roxmltree::Document<'_>, before: usize) -> Vec<Held> {
    let mut out: Vec<Held> = Vec::new();
    for part in doc.descendants().filter(|n| n.tag_name().name() == "contentPart") {
        let Some(ink) = part.attribute((R, "id")) else { continue };
        // Word has a second choice within the first at times: the one farthest out holds it all.
        let round = part.ancestors().filter(|n| n.tag_name().name() == "AlternateContent").last();
        let object = round.or_else(|| part.ancestors().find(|n| n.tag_name().name() == "drawing")).unwrap_or(part);
        let range = object.range().start - before..object.range().end - before;
        if out.iter().any(|h| h.range == range) {
            continue;
        }
        let within = |name: &'static str| object.descendants().filter(move |n| n.tag_name().name() == name);
        let own = part.descendants().find(|n| n.tag_name().name() == "cNvPr").or_else(|| within("docPr").next());
        let number = |n: Option<roxmltree::Node<'_, '_>>, a: &str| n.and_then(|n| n.attribute(a)).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.) / EMU;
        let xfrm = part.children().find(|n| n.tag_name().name() == "xfrm");
        let inside = |name: &str| xfrm.and_then(|x| x.children().find(|n| n.tag_name().name() == name));
        let (off, ext) = (inside("off"), inside("ext").or_else(|| within("extent").next()));
        let (x, y) = (number(off, "x"), number(off, "y"));
        out.push(Held {
            range,
            id: own.and_then(|n| n.attribute("id")).and_then(|v| v.parse().ok()),
            name: own.and_then(|n| n.attribute("name")).unwrap_or_default().to_string(),
            ink: ink.to_string(),
            picture: within("imagedata").find_map(|n| n.attribute((R, "id"))).or_else(|| within("blip").find_map(|n| n.attribute((R, "embed")))).map(str::to_string),
            frame: Frame::new(x, y, x + number(ext, "cx"), y + number(ext, "cy")),
        });
    }
    out
}

/// The markup of an object that is there, for its drawing as it is now: every size and place in it said anew, and all else in it, its name, its words for who cannot see it, how it is turned and wrapped, as it was. `was` is the box the drawing had. None where it is no ink object.
pub fn refitted(xml: &str, was: Frame, w: &Written) -> Option<String> {
    let bare = roxmltree::Document::parse(xml).is_ok();
    let (text, before) = if bare { (xml.to_string(), 0) } else { whole(xml) };
    let doc = roxmltree::Document::parse(&text).ok()?;
    let part = doc.descendants().find(|n| n.tag_name().name() == "contentPart")?;
    let (cx, cy) = extent(&w.frame);
    let by = [w.frame.x0 - was.x0, w.frame.y0 - was.y0];
    let floats = part.ancestors().any(|n| matches!(n.tag_name().name(), "anchor" | "inline"));
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    // An attribute's words said anew, or with none, all of it and the room before it taken out.
    let mut put = |n: roxmltree::Node<'_, '_>, name: &str, value: Option<String>| {
        if let Some(a) = n.attributes().find(|a| a.name() == name) {
            edits.push(match value {
                Some(value) => (a.range_value(), value),
                None => (a.range().start.saturating_sub(1)..a.range().end, String::new()),
            });
        }
    };
    for n in doc.descendants().filter(|n| n.is_element()) {
        let up = n.parent_element().map(|p| p.tag_name().name()).unwrap_or_default();
        let ours = n.ancestors().any(|a| a == part);
        match (n.tag_name().name(), up) {
            ("off", "xfrm") if ours && !floats => {
                put(n, "x", Some(emu(w.frame.x0).to_string()));
                put(n, "y", Some(emu(w.frame.y0).to_string()));
            }
            ("ext", "xfrm") if ours => {
                put(n, "cx", Some(cx.to_string()));
                put(n, "cy", Some(cy.to_string()));
            }
            ("off", "xfrm") => {
                put(n, "x", Some(emu(w.shows.x0).to_string()));
                put(n, "y", Some(emu(w.shows.y0).to_string()));
            }
            ("ext", "xfrm") => {
                put(n, "cx", Some(emu(w.shows.wide()).to_string()));
                put(n, "cy", Some(emu(w.shows.tall()).to_string()));
            }
            ("extent", _) => {
                put(n, "cx", Some(cx.to_string()));
                put(n, "cy", Some(cy.to_string()));
            }
            ("shape", _) if n.tag_name().namespace() == Some(V) => {
                let style = n.attribute("style").unwrap_or_default();
                let of = |v: &str, more: f64| v.trim().strip_suffix("pt").and_then(|v| v.parse::<f64>().ok()).map_or(v.to_string(), |v| format!("{}pt", ((v + more) * 100.).round() / 100.));
                // The picture's edges are farther out or in than they were, by how wide its pens are now: near enough that of its corner.
                let now = style.split(';').map(|s| match s.split_once(':') {
                    Some(("margin-left", v)) => format!("margin-left:{}", of(v, by[0])),
                    Some(("margin-top", v)) => format!("margin-top:{}", of(v, by[1])),
                    Some(("width", _)) => format!("width:{}pt", (w.shows.wide() * 100.).round() / 100.),
                    Some(("height", _)) => format!("height:{}pt", (w.shows.tall() * 100.).round() / 100.),
                    _ => s.to_string(),
                });
                put(n, "style", Some(said(&now.collect::<Vec<_>>().join(";"))));
                // What Word keeps of the object as it was, for itself: it would put that in the new one's place.
                put(n, "gfxdata", None);
            }
            _ => {}
        }
    }
    for (k, name) in ["positionH", "positionV"].into_iter().enumerate() {
        let at = doc.descendants().find(|n| n.tag_name().name() == name).and_then(|n| n.children().find(|c| c.tag_name().name() == "posOffset")).and_then(|n| n.first_child()).filter(|t| t.is_text());
        if let Some((t, v)) = at.and_then(|t| Some((t, t.text()?.trim().parse::<i64>().ok()?))) {
            edits.push((t.range(), (v + emu(by[k])).to_string()));
        }
    }
    if let Some(n) = doc.descendants().find(|n| n.tag_name().name() == "effectExtent") {
        let r = n.range();
        edits.push((r.clone(), format!("<{}:effectExtent {}/>", text[r.start + 1..].split(':').next().unwrap_or("wp"), effect(w))));
    }
    edits.sort_by_key(|e| std::cmp::Reverse(e.0.start));
    let mut out = text.clone();
    for (range, words) in edits {
        out.replace_range(range, &words);
    }
    Some(if bare { out } else { out[before..out.len() - "</x>".len()].to_string() })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::stroke::{Brush, Dot, Effect, Kind, Stroke};
    use super::*;

    fn drawing(x: f64) -> Drawing {
        let pen = Arc::new(Brush::new(Kind::Pen, 0xE71224, 0.35, Effect::None));
        Drawing::new(0, vec![Stroke::new(pen, vec![Dot::new([x, 80.], 0.5), Dot::new([x + 100., 120.], 0.5)])])
    }

    const NAMES: Named = Named { id: 7, name: "Ink & 6", ink: "rId4", picture: "rId5" };

    #[test]
    fn each_object_says_where_its_ink_is_and_is_found_again() {
        let w = written(&drawing(30.)).unwrap();
        for (xml, corner) in [(slide(&w, NAMES), [30., 80.]), (sheet(&w, NAMES), [30., 80.]), (word(&w, NAMES, Stands::default()), [0., 0.])] {
            // It says all its own names.
            assert!(roxmltree::Document::parse(&xml).is_ok(), "{xml}");
            let all = held(&xml);
            assert_eq!(all.len(), 1);
            let h = &all[0];
            assert_eq!((h.range.clone(), h.id, h.name.as_str(), h.ink.as_str(), h.picture.as_deref()), (0..xml.len(), Some(7), "Ink & 6", "rId4", Some("rId5")));
            assert!((h.frame.x0 - corner[0]).abs() < 0.01 && (h.frame.y0 - corner[1]).abs() < 0.01 && (h.frame.wide() - 100.).abs() < 0.05, "{h:?}");
            let back = inkml::open(&w.inkml, Some(h.frame), 1, 0).unwrap();
            assert!((back.frame().wide() - 100.).abs() < 0.05);
        }
        assert!(w.picture.starts_with(b"\x89PNG") && w.shows.x0 < w.frame.x0);
    }

    #[test]
    fn an_object_changed_keeps_what_else_it_says() {
        let was = drawing(30.);
        let w = written(&was).unwrap();
        let now = written(&drawing(130.)).unwrap();
        let xml = slide(&w, NAMES).replace("<p14:cNvPr ", "<p14:cNvPr descr=\"a line\" ").replace("<p14:xfrm>", "<p14:xfrm rot=\"60000\">");
        let out = refitted(&xml, was.frame(), &now).unwrap();
        assert!(out.contains("descr=\"a line\"") && out.contains("<p14:xfrm rot=\"60000\"><a:off x=\"1651000\" y=\"1016000\"/>"), "{out}");
        assert_eq!(held(&out)[0].frame.x0, 130.);
        // One cut from a document, with its names said elsewhere.
        let doc = word(&w, NAMES, Stands { from: ("column", "paragraph"), origin: [20., 60.], ..Default::default() });
        let piece = doc.replace(&format!(" xmlns:mc=\"{MC}\" xmlns:w=\"{W}\""), "").replace("<v:shape ", "<v:shape o:gfxdata=\"UEsD&#xA;Bg==\" ");
        let out = refitted(&piece, was.frame(), &now).unwrap();
        assert!(out.contains(&format!("<wp:posOffset>{}</wp:posOffset>", emu(110.))) && !out.contains("gfxdata") && out.starts_with("<mc:AlternateContent>"), "{out}");
        assert_eq!(held(&out).len(), 1);
        assert!(refitted("<p:sp/>", was.frame(), &now).is_none());
    }

    /// The objects of files Word, PowerPoint and Excel saved themselves (`tests/files/ink`), and the ink of one.
    #[test]
    fn what_office_writes_is_read_and_kept() {
        const WORD: &str = include_str!("../../tests/files/ink/word-object.xml");
        const DECK: &str = include_str!("../../tests/files/ink/powerpoint-object.xml");
        const SHEET: &str = include_str!("../../tests/files/ink/excel-object.xml");
        const INK: &str = include_str!("../../tests/files/ink/word-ink.xml");
        for (xml, size, corner) in [(WORD, (1999080, 360), None), (DECK, (2159280, 572040), Some((457200, 1168400))), (SHEET, (3240000, 1224000), Some((609600, 184150)))] {
            let all = held(xml);
            assert_eq!(all.len(), 1);
            let h = &all[0];
            assert!(h.name.starts_with("Ink") || h.name.starts_with("墨迹"), "{h:?}");
            assert!(!h.ink.is_empty() && h.picture.as_ref().is_some_and(|p| *p != h.ink) && h.id.is_some());
            assert_eq!((emu(h.frame.wide()), emu(h.frame.tall())), size);
            assert!(corner.is_none_or(|c| (emu(h.frame.x0), emu(h.frame.y0)) == c));
            // Word's ink in each of them: a line all but as long as the object says, and written back letter for letter.
            let d = inkml::open(INK, Some(h.frame), 1, 0).unwrap();
            assert_eq!(inkml::write(&d), INK);
            assert_eq!(d.strokes[0].brush.kind(), Kind::Highlighter);
            // Drawn on, the object is as large as the drawing, and what it said besides it still says.
            let mut d = d.fitted(d.frame().moved([40., 50.]));
            d.strokes.push(Stroke::new(Arc::new(Brush::default()), vec![Dot::new([10., 20.], 0.5), Dot::new([60., 90.], 0.5)]));
            let w = written(&d).unwrap();
            assert!(w.inkml.contains(INK.split("<inkml:trace ").nth(1).unwrap().split("</inkml:ink>").next().unwrap()));
            let now = refitted(xml, h.frame, &w).unwrap();
            let again = held(&now);
            assert_eq!((again[0].name.as_str(), again[0].id, again[0].ink.as_str(), again[0].picture.as_deref()), (h.name.as_str(), h.id, h.ink.as_str(), h.picture.as_deref()));
            assert_eq!((emu(again[0].frame.wide()), emu(again[0].frame.tall())), extent(&d.frame()));
            for said in ["creationId", "relativeHeight=\"", "wrapNone", "mso-wrap-style:square", "macro=\"\"", "xdr:from"] {
                assert_eq!(xml.matches(said).count(), now.matches(said).count(), "{said}");
            }
            assert!(!now.contains("gfxdata"));
        }
    }
}
