//! What a drawing says of itself beyond the model stays in the file. (Studio addition.)

use std::io::{Read, Write};

use wordcraft_doc::drawn::Preset;
use wordcraft_doc::para::ShapeKind;
use wordcraft_doc::props::Rgb;
use wordcraft_doc::{Block, Document, InlineObject, Paragraph};

/// The file with a part's text changed.
fn changed(bytes: &[u8], part: &str, f: impl Fn(String) -> String) -> Vec<u8> {
    let mut from = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut to = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..from.len() {
        let mut file = from.by_index(i).unwrap();
        let (name, mut data) = (file.name().to_string(), Vec::new());
        file.read_to_end(&mut data).unwrap();
        if name == part {
            data = f(String::from_utf8(data).unwrap()).into_bytes();
        }
        to.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        to.write_all(&data).unwrap();
    }
    to.finish().unwrap().into_inner()
}

fn text(bytes: &[u8], part: &str) -> String {
    let mut out = String::new();
    zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap().by_name(part).unwrap().read_to_string(&mut out).unwrap();
    out
}

fn first(doc: &mut Document) -> &mut InlineObject {
    let Block::Para(p) = std::sync::Arc::make_mut(&mut doc.body[0]) else { panic!() };
    &mut p.objects[0]
}

const PROPS: &str = "<wps:spPr><a:xfrm rot=\"600000\"><a:off x=\"0\" y=\"0\"/><a:ext cx=\"1270000\" cy=\"635000\"/></a:xfrm><a:prstGeom prst=\"wedgeRectCallout\"><a:avLst><a:gd name=\"adj1\" fmla=\"val -30000\"/><a:gd name=\"adj2\" fmla=\"val 90000\"/></a:avLst></a:prstGeom><a:gradFill><a:gsLst><a:gs pos=\"0\"><a:srgbClr val=\"FF0000\"/></a:gs><a:gs pos=\"100000\"><a:schemeClr val=\"accent1\"/></a:gs></a:gsLst><a:lin ang=\"5400000\"/></a:gradFill><a:ln w=\"25400\" cap=\"rnd\"><a:solidFill><a:srgbClr val=\"00AA00\"/></a:solidFill><a:prstDash val=\"dash\"/></a:ln><a:scene3d><a:camera prst=\"x\"/></a:scene3d></wps:spPr><wps:style><a:lnRef idx=\"2\"><a:schemeClr val=\"accent1\"/></a:lnRef></wps:style>";

fn callout() -> Vec<u8> {
    let mut d = Document::new();
    let story = d.add_part(wordcraft_doc::PartKind::TextBox, vec![wordcraft_doc::para_block(Paragraph::with_text("said", Default::default()))]);
    let shape = InlineObject::Shape { kind: ShapeKind::Rectangle, w: 100.0, h: 50.0, fill: Some(Rgb(1, 2, 3)), stroke: None, stroke_width: 1.0, float: Default::default(), story: Some(story), freeform: None, effects: Default::default(), extra: Default::default() };
    let mut p = Paragraph::new();
    p.insert_object(0, shape, &Default::default()).unwrap();
    d.body = vec![wordcraft_doc::para_block(p)];
    changed(&crate::write(&d).unwrap(), "word/document.xml", |s| {
        let (a, b) = (s.find("<wps:spPr>").unwrap(), s.find("</wps:spPr>").unwrap() + 11);
        let s = format!("{}{PROPS}{}", &s[..a], &s[b..]);
        s.replace("<wps:bodyPr/>", "<wps:bodyPr lIns=\"0\" tIns=\"12700\" anchor=\"ctr\"><a:spAutoFit/></wps:bodyPr>")
    })
}

/// Its outline, its fill of two colors, its dashes, the room in it: all there after a save, and each
/// alone gives way to what it is made.
#[test]
fn a_shape_keeps_what_the_model_has_no_field_for() {
    let file = callout();
    let mut doc = crate::read(&file).unwrap();
    let InlineObject::Shape { kind, extra, float, story, .. } = first(&mut doc).clone() else { panic!() };
    assert_eq!((kind, float.rot, extra.preset.clone().map(|p| p.name)), (ShapeKind::TextBox, 10.0, Some("wedgeRectCallout".into())));
    assert_eq!(doc.parts[&story.unwrap()].body.inset, Some([0, 1000, 7200, 3600]));
    let out = text(&crate::write(&doc).unwrap(), "word/document.xml");
    for part in ["wedgeRectCallout", "val -30000", "<a:gradFill>", "accent1", "<a:prstDash val=\"dash\"/>", "cap=\"rnd\"", "<a:scene3d>", "<wps:style", "<a:spAutoFit/>", "tIns=\"12700\""] {
        assert!(out.contains(part), "{part}: {out}");
    }
    let again = crate::read(&crate::write(&doc).unwrap()).unwrap();
    let twice = text(&crate::write(&again).unwrap(), "word/document.xml");
    let at = out.bytes().zip(twice.bytes()).position(|(a, b)| a != b);
    assert!(at.is_none(), "{}\n{}", &out[at.unwrap_or(0) - 80..][..300], &twice[at.unwrap_or(0) - 80..][..300]);
    // Another fill, and the line and the rest stay.
    if let InlineObject::Shape { fill, .. } = first(&mut doc) {
        *fill = Some(Rgb(0, 0, 255));
    }
    let out = text(&crate::write(&doc).unwrap(), "word/document.xml");
    assert!(out.contains("0000FF") && !out.contains("gradFill") && out.contains("prstDash") && out.contains("wedgeRectCallout"), "{out}");
    // Another line keeps its dashes, another outline the fill.
    if let InlineObject::Shape { stroke_width, extra, .. } = first(&mut doc) {
        *stroke_width = 5.0;
        extra.preset = Some(Preset::new("cloudCallout"));
    }
    let out = text(&crate::write(&doc).unwrap(), "word/document.xml");
    assert!(out.contains("w=\"63500\"") && out.contains("prstDash") && out.contains("cloudCallout") && !out.contains("wedgeRect"), "{out}");
}

/// A picture's frame, the vector picture it stands for and its link are there after a save, and stay with it when it is turned or cut.
#[test]
fn a_picture_keeps_its_frame_and_its_link() {
    let mut d = Document::new();
    let mut png = Vec::from([0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    png.extend([0; 32]);
    d.media.insert("a.png".into(), std::sync::Arc::new(png));
    let mut p = Paragraph::new();
    p.insert_object(0, InlineObject::Image { media: "a.png".into(), w: 10.0, h: 10.0, alt: String::new(), float: Default::default(), crop: [0.0; 4], ole: None }, &Default::default()).unwrap();
    d.body = vec![wordcraft_doc::para_block(p)];
    let file = changed(&crate::write(&d).unwrap(), "word/document.xml", |s| {
        let s = s.replace("<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr>", "<a:prstGeom prst=\"ellipse\"><a:avLst/></a:prstGeom><a:ln w=\"12700\"><a:solidFill><a:srgbClr val=\"123456\"/></a:solidFill></a:ln></pic:spPr>");
        let at = s.find("<a:blip ").unwrap();
        let end = at + s[at..].find("/>").unwrap();
        let s = format!("{}><a:lum bright=\"20000\"/></a:blip>{}", &s[..end], &s[end + 2..]);
        let at = s.find("<wp:docPr").unwrap();
        let end = at + s[at..].find("/>").unwrap();
        format!("{}><a:hlinkClick r:id=\"rIdL\"/></wp:docPr>{}", &s[..end], &s[end + 2..])
    });
    let file = changed(&file, "word/_rels/document.xml.rels", |s| s.replace("</Relationships>", "<Relationship Id=\"rIdL\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"https://example.com/\" TargetMode=\"External\"/></Relationships>"));
    let mut doc = crate::read(&file).unwrap();
    if let InlineObject::Image { crop, float, .. } = first(&mut doc) {
        (crop[0], float.rot) = (0.25, 30.0);
    }
    let bytes = crate::write(&doc).unwrap();
    let out = text(&bytes, "word/document.xml");
    for part in ["prst=\"ellipse\"", "123456", "a:lum bright", "hlinkClick", "l=\"25000\"", "rot=\"1800000\""] {
        assert!(out.contains(part), "{part}: {out}");
    }
    assert!(text(&bytes, "word/_rels/document.xml.rels").contains("https://example.com/"));
    assert_eq!(crate::read(&bytes).unwrap().media.len(), 1);
}
