//! How a piece goes into each engine's document, and comes out of it again:
//! a workbook's sheet and a document keep an object they know none of with
//! all its parts, and a deck's shape keeps its XML, with the parts among
//! the deck's media. `docs/parts.md` has the steps.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use gridcraft_model::{Anchor, Color, Preserved, PreservedPart, PreservedRel, PreservedXml, Shape, ShapeKind, Sheet};
use wordcraft_doc::graphic::{Embedded, EmbeddedRef, Graphic, GraphicItem, GraphicKind};
use wordcraft_doc::para::InlineObject;
use wordcraft_doc::Document;

use super::{diagram, Part, Piece, NS_A, REL};

const NS_XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";

// -- a sheet ---------------------------------------------------------------------

fn slot(id: u32) -> String {
    format!("object:{id}")
}

/// Puts a piece on a sheet at `anchor`, or puts it in the place of the one
/// of that `id`. The number is one no picture, chart or shape of the sheet
/// has. The sheet's writer writes it with its parts; its reader finds an
/// icon's or a cut picture's PNG a picture and the rest an object it does
/// not draw (`gridcraft_xlsx::is_stranger`), which the host draws.
pub fn sheet(sheet: &mut Sheet, piece: Piece, anchor: Anchor, id: u32) {
    fn keep(part: &Part, name: &str, all: &mut Vec<PreservedPart>) {
        let mut rels = Vec::new();
        for (k, own) in part.own.iter().enumerate() {
            let to = format!("{}x{k}.{}", name.rsplit_once('.').map_or(name, |n| n.0), own.ext);
            keep(own, &to, all);
            rels.push(PreservedRel { id: own.id.clone(), rel_type: own.rel.into(), target: to, external: false });
        }
        all.push(PreservedPart { name: name.into(), content_type: part.kind.into(), data: Arc::from(&part.bytes[..]), rels });
    }
    let at = sheet.shapes.iter().position(|s| s.id == id);
    sheet_drop(sheet, id);
    let kept = Arc::make_mut(sheet.preserved.get_or_insert_default());
    // Ids and names no other object's part has, a dropped one's included:
    // the writer gives the parts their names in the file.
    let free = (1..).find(|n| !kept.package_rels.iter().any(|r| r.id.starts_with(&format!("rIdPart{id}n{n}x")))).unwrap_or(1);
    let mut k = 0;
    let piece = piece.tied(|_| {
        k += 1;
        format!("rIdPart{id}n{free}x{k}")
    });
    for part in &piece.parts {
        let name = format!("xl/{}/{}.{}", part.folder, part.id, part.ext);
        keep(part, &name, &mut kept.parts);
        kept.package_rels.push(PreservedRel { id: part.id.clone(), rel_type: part.rel.into(), target: name, external: false });
    }
    // Its place is written from `anchor`; the one here only has to be read.
    let xml = format!("<xdr:absoluteAnchor xmlns:xdr=\"{NS_XDR}\" xmlns:a=\"{NS_A}\" xmlns:r=\"{REL}\"><xdr:pos x=\"0\" y=\"0\"/><xdr:ext cx=\"1\" cy=\"1\"/>{}<xdr:clientData/></xdr:absoluteAnchor>", piece.xml);
    kept.elements.push(PreservedXml { slot: slot(id), xml });
    let shape = Shape { id, kind: ShapeKind::Icon, anchor, fill: Color::Auto, line: Color::Auto, text: String::new(), format: Default::default() };
    sheet.shapes.insert(at.unwrap_or(sheet.shapes.len()).min(sheet.shapes.len()), shape);
}

/// The object of a sheet as its file has it, by the number of its shape or
/// picture: `Diagram::read`, `Equation::read`, `icons::svg_of` and
/// `Model::read` take it.
pub fn sheet_xml(sheet: &Sheet, id: u32) -> Option<&str> {
    let at = slot(id);
    sheet.preserved.as_ref()?.elements.iter().find(|e| e.slot == at).map(|e| e.xml.as_str())
}

/// The part an object of a sheet names by `rel`, for `diagram::Source::of`.
pub fn sheet_part(sheet: &Sheet, rel: &str) -> Option<Part> {
    fn of(kept: &Preserved, rel: &PreservedRel, deep: usize) -> Option<Part> {
        let part = kept.parts.iter().find(|p| p.name == rel.target)?;
        let own = if deep > 3 { vec![] } else { part.rels.iter().filter(|r| !r.external).filter_map(|r| of(kept, r, deep + 1)).collect() };
        diagram::part_of(&rel.id, &rel.rel_type, part.name.rsplit('.').next().unwrap_or(""), part.data.to_vec(), own)
    }
    let kept = sheet.preserved.as_ref()?;
    of(kept, kept.package_rels.iter().find(|r| r.id == rel && !r.external)?, 0)
}

/// The bytes of the part an object of a sheet names by `rel`, whatever it
/// is, for `Model::read`.
pub fn sheet_bytes(sheet: &Sheet, rel: &str) -> Option<Vec<u8>> {
    let kept = sheet.preserved.as_ref()?;
    let to = &kept.package_rels.iter().find(|r| r.id == rel && !r.external)?.target;
    kept.parts.iter().find(|p| p.name == *to).map(|p| p.data.to_vec())
}

/// Takes an object `sheet` put there, a picture or a stranger of the file's
/// off the sheet, with the parts nothing else on it names.
pub fn sheet_drop(sheet: &mut Sheet, id: u32) {
    let at = slot(id);
    sheet.shapes.retain(|s| s.id != id || !gridcraft_xlsx::is_stranger(s));
    sheet.images.retain(|i| i.id != id);
    let Some(kept) = sheet.preserved.as_mut() else { return };
    let Some(gone) = kept.elements.iter().find(|e| e.slot == at).map(|e| e.xml.clone()) else { return };
    let kept = Arc::make_mut(kept);
    kept.elements.retain(|e| e.slot != at);
    let ids = |xml: &str, kept: &Preserved| -> HashSet<String> {
        let mut named: HashSet<String> = kept.package_rels.iter().filter(|r| xml.contains(&format!("\"{}\"", r.id))).map(|r| r.id.clone()).collect();
        // A diagram's drawing is named inside its data.
        for data in kept.package_rels.iter().filter(|r| named.contains(&r.id) && r.rel_type.ends_with("/diagramData")).collect::<Vec<_>>() {
            let text = kept.parts.iter().find(|p| p.name == data.target).map(|p| String::from_utf8_lossy(&p.data).into_owned()).unwrap_or_default();
            named.extend(kept.package_rels.iter().filter(|r| text.contains(&format!("relId=\"{}\"", r.id))).map(|r| r.id.clone()));
        }
        named
    };
    let mut loose = ids(&gone, kept);
    for e in kept.elements.iter() {
        for id in ids(&e.xml, kept) {
            loose.remove(&id);
        }
    }
    kept.package_rels.retain(|r| !loose.contains(&r.id));
    let mut named: HashSet<String> = HashSet::new();
    let mut next: Vec<String> = kept.package_rels.iter().chain(&kept.rels).chain(kept.vml.iter().flat_map(|v| &v.rels)).chain(kept.parts.iter().filter(|p| p.content_type.is_empty()).flat_map(|p| &p.rels)).filter(|r| !r.external).map(|r| r.target.clone()).collect();
    while let Some(name) = next.pop() {
        if named.insert(name.clone()) {
            next.extend(kept.parts.iter().filter(|p| p.name == name).flat_map(|p| &p.rels).filter(|r| !r.external).map(|r| r.target.clone()));
        }
    }
    kept.parts.retain(|p| p.content_type.is_empty() || named.contains(&p.name));
}

// -- a page ----------------------------------------------------------------------

/// Where the document's engine lists the parts it keeps
/// (`wordcraft-docx`, `package.rs`): a line for each, and one for each of
/// its own relationships.
pub const KEPT: &str = "wordcraft:embedded.parts";

/// A piece as an object of a line of text: its parts go into the document,
/// and the host puts the object in at the caret. It is drawn as its
/// picture. A 3D model is not taken: its run has two drawings, which the
/// engine's writer has no room for.
pub fn page(doc: &mut Document, piece: Piece, alt: &str) -> Option<InlineObject> {
    fn keep(part: &Part, name: &str, doc: &mut Document, list: &mut String) {
        list.push_str(&format!("P\t{name}\t{}\n", part.kind));
        for (k, own) in part.own.iter().enumerate() {
            let to = format!("{}x{k}.{}", name.rsplit_once('.').map_or(name, |n| n.0), own.ext);
            keep(own, &to, doc, list);
            list.push_str(&format!("R\t{name}\t{}\t{}\t{to}\tI\n", own.id, own.rel));
        }
        doc.passthrough.insert(name.into(), part.bytes.clone());
    }
    if piece.fallback.is_some() {
        return None;
    }
    let n = (1..).find(|n| !doc.passthrough.keys().any(|k| k.contains(&format!("/rIdPart{n}x"))))?;
    let mut k = 0;
    let piece = piece.tied(|_| {
        k += 1;
        format!("rIdPart{n}x{k}")
    });
    let mut list = doc.passthrough.get(KEPT).map(|l| String::from_utf8_lossy(l).into_owned()).unwrap_or_default();
    let mut refs = Vec::new();
    for part in &piece.parts {
        let name = format!("word/{}/{}.{}", part.folder, part.id, part.ext);
        keep(part, &name, doc, &mut list);
        refs.push(EmbeddedRef { id: part.id.clone(), kind: part.rel.into(), target: name, external: false });
    }
    doc.passthrough.insert(KEPT.into(), Arc::new(list.into_bytes()));
    let media = doc.add_media(piece.picture.to_vec(), "png");
    let (w, h) = piece.size;
    // The engine reads the XML alone.
    let xml = piece.xml.replacen("<a:graphic", &format!("<a:graphic xmlns:r=\"{REL}\""), 1);
    let xml = if piece.xml.split('>').next().is_some_and(|t| t.contains("xmlns:r=")) { piece.xml } else { xml };
    let graphic = Graphic { kind: GraphicKind::Diagram, items: vec![GraphicItem::Image { rect: [0., 0., w, h], media }], w, h, source: Some(Arc::new(Embedded { xml, refs })), smart_art: None, chart: None };
    Some(InlineObject::Graphic { w, h, alt: alt.into(), float: Default::default(), graphic: Arc::new(graphic) })
}

/// The part an object of a document names by `rel`, for `diagram::Source::of`
/// with the object's `source.xml`.
pub fn page_part(doc: &Document, of: &Embedded, rel: &str) -> Option<Part> {
    type Rels = BTreeMap<String, Vec<(String, String, String)>>;
    fn part(doc: &Document, rels: &Rels, (id, kind, name): (&str, &str, &str), deep: usize) -> Option<Part> {
        let bytes = doc.passthrough.get(name)?.to_vec();
        let own = if deep > 3 { vec![] } else { rels.get(name).into_iter().flatten().filter_map(|(i, k, n)| part(doc, rels, (i, k, n), deep + 1)).collect() };
        diagram::part_of(id, kind, name.rsplit('.').next().unwrap_or(""), bytes, own)
    }
    let mut rels = Rels::new();
    let list = doc.passthrough.get(KEPT).map(|l| String::from_utf8_lossy(l).into_owned()).unwrap_or_default();
    for line in list.lines() {
        if let ["R", of, id, kind, to, "I"] = line.split('\t').collect::<Vec<_>>()[..] {
            rels.entry(of.into()).or_default().push((id.into(), kind.into(), to.into()));
        }
    }
    let r = of.refs.iter().find(|r| r.id == rel && !r.external)?;
    part(doc, &rels, (&r.id, &r.kind, &r.target), 0)
}

// -- a slide ---------------------------------------------------------------------

/// A name for a part by its number in the deck's media, in an attribute:
/// the deck's writer puts the slide's relationship to it there.
const FILE: &str = "studio:";
/// The same inside a part, for one it is itself related to.
const OWN: &str = "studio-own:";

/// A piece as the XML of a deck's shape (`ShapeKind::Opaque`), with its
/// parts among the deck's media: `media` takes one in by a file name, a
/// content type and its bytes, and gives its number. The shape's `preview`
/// is the piece's picture, taken in the same way.
pub fn slide(piece: &Piece, media: &mut dyn FnMut(&str, &str, Vec<u8>) -> u32) -> String {
    fn take(part: &Part, others: &[(String, String)], media: &mut dyn FnMut(&str, &str, Vec<u8>) -> u32) -> u32 {
        let own: Vec<(String, String)> = part.own.iter().map(|p| (p.id.clone(), format!("{OWN}{}:{}", take(p, &[], media), p.rel))).collect();
        let bytes = if part.ext == "xml" { named(&named(&String::from_utf8_lossy(&part.bytes), &own), others).into_bytes() } else { part.bytes.to_vec() };
        media(&format!("{}1.{}", part.stem, part.ext), part.kind, bytes)
    }
    fn named(text: &str, ids: &[(String, String)]) -> String {
        ids.iter().fold(text.to_string(), |t, (was, is)| t.replace(&format!("\"{was}\""), &format!("\"{is}\"")))
    }
    // One that names another comes after it: a diagram's data names its drawing.
    let names_another = |p: &&Part| p.ext == "xml" && piece.parts.iter().any(|o| o.id != p.id && String::from_utf8_lossy(&p.bytes).contains(&format!("\"{}\"", o.id)));
    let (last, first): (Vec<&Part>, Vec<&Part>) = piece.parts.iter().partition(names_another);
    let mut ids: Vec<(String, String)> = Vec::new();
    for part in first.into_iter().chain(last) {
        let n = take(part, &ids, media);
        ids.push((part.id.clone(), format!("{FILE}{n}:{}", part.rel)));
    }
    let xml = named(&piece.xml, &ids);
    // It stands alone in the shape, so it says itself what its prefixes are.
    let root = xml.find([' ', '>', '/']).unwrap_or(xml.len());
    let tag = &xml[..xml.find('>').unwrap_or(xml.len())];
    let spaces: String = [("a", NS_A), ("r", REL), ("p", "http://schemas.openxmlformats.org/presentationml/2006/main")].iter().filter(|(p, _)| !tag.contains(&format!("xmlns:{p}="))).map(|(p, uri)| format!(" xmlns:{p}=\"{uri}\"")).collect();
    format!("{}{spaces}{}", &xml[..root], &xml[root..])
}

/// The part a shape's XML from `slide` names, for `diagram::Source::of`:
/// `media` gives a file's name and bytes by its number in the deck.
pub fn slide_part(rel: &str, media: &dyn Fn(u32) -> Option<(String, Arc<Vec<u8>>)>) -> Option<Part> {
    let (n, kind) = rel.strip_prefix(FILE).or_else(|| rel.strip_prefix(OWN))?.split_once(':')?;
    let (name, bytes) = media(n.parse().ok()?)?;
    let ext = name.rsplit('.').next().unwrap_or("");
    let own = if ext == "xml" {
        let text = String::from_utf8_lossy(&bytes);
        let ids: std::collections::BTreeSet<&str> = text.split('"').filter(|v| v.starts_with(OWN)).collect();
        ids.into_iter().filter_map(|id| slide_part(id, media)).collect()
    } else {
        vec![]
    };
    diagram::part_of(rel, kind, ext, bytes.to_vec(), own)
}

/// The bytes of the part a shape's XML names, for `Model::read`.
pub fn slide_bytes(rel: &str, media: &dyn Fn(u32) -> Option<(String, Arc<Vec<u8>>)>) -> Option<Vec<u8>> {
    media(rel.strip_prefix(FILE)?.split_once(':')?.0.parse().ok()?).map(|m| m.1.to_vec())
}

#[cfg(test)]
mod tests {
    use gridcraft_model::Anchor;
    use wordcraft_doc::para::InlineObject;

    use super::super::diagram::{Add, Diagram, Layout, Source};
    use super::super::equation::Equation;
    use super::super::sample::{read, related};
    use super::super::{icons, model3d, sample, Frame, Home, Theme};
    use super::*;

    fn frame(home: Home, id: u32) -> Frame {
        Frame { home, id, name: "Diagram 1".into(), alt: String::new(), at: (0., 0.), size: (300., 200.) }
    }

    fn drawn() -> Diagram {
        let mut d = Diagram::new(Layout::of("process1").unwrap());
        d.set_text(0, "First");
        d
    }

    fn anchor(row: u32) -> Anchor {
        Anchor { cell: gridcraft_core::CellRef { row, col: 2 }, dx: 4., dy: 2., width: 400., height: 266., mode: Default::default() }
    }

    /// Everything a workbook is given is in it once saved, and once opened and saved again.
    #[test]
    fn a_sheet_takes_pieces_in_keeps_them_and_lets_them_go() {
        let theme = Theme::default();
        let mut wb = gridcraft_engine::io::open_bytes("x.xlsx", &sample::sheet(&theme, &[], &[])).unwrap().0;
        let s = Arc::make_mut(&mut wb.sheets[0]);
        let bare = s.preserved.clone();
        let icon = || icons::named("heart").unwrap().piece(Default::default(), &Default::default(), &theme, &frame(Home::Sheet, 8)).unwrap();
        sheet(s, drawn().piece(&frame(Home::Sheet, 7), &theme).unwrap(), anchor(3), 7);
        sheet(s, icon(), anchor(20), 8);
        sheet(s, Equation::linear("a/b").piece(&frame(Home::Sheet, 9), &theme).unwrap(), anchor(40), 9);
        let once = gridcraft_engine::io::save_bytes(&wb, "x.xlsx").unwrap();
        let (mut again, warnings) = gridcraft_engine::io::open_bytes("x.xlsx", &once).unwrap();
        assert!(!warnings.iter().any(|w| w.starts_with("not kept")), "{warnings:?}");
        for bytes in [once, gridcraft_engine::io::save_bytes(&again, "x.xlsx").unwrap()] {
            let files = read(&bytes);
            let part = files.keys().find(|k| k.starts_with("xl/drawings/drawing")).unwrap().clone();
            let xml = String::from_utf8_lossy(&files[&part]).into_owned();
            assert!(xml.contains("svgBlip") && xml.contains("a14:m") && xml.contains("<xdr:row>3</xdr:row>"), "{xml}");
            let got = Diagram::read(Source::of(&xml, &|id| related(&files, &part, id)).unwrap()).unwrap();
            assert_eq!(got.items()[0].text, "First");
            assert!(got.items().len() == 3 && !got.is_changed());
        }
        // Read from the sheet itself, changed, and put in its own place.
        let s = Arc::make_mut(&mut again.sheets[0]);
        let id = s.shapes.iter().map(|x| x.id).find(|id| sheet_xml(s, *id).is_some_and(|x| x.contains("relIds"))).unwrap();
        let mut d = Diagram::read(Source::of(sheet_xml(s, id).unwrap(), &|r| sheet_part(s, r)).unwrap()).unwrap();
        d.add(Some(0), Add::After);
        let (many, parts) = (s.shapes.len(), s.preserved.as_ref().unwrap().parts.len());
        sheet(s, d.piece(&frame(Home::Sheet, id), &theme).unwrap(), anchor(3), id);
        assert_eq!((s.shapes.len(), s.preserved.as_ref().unwrap().parts.len()), (many, parts));
        let got = Diagram::read(Source::of(sheet_xml(s, id).unwrap(), &|r| sheet_part(s, r)).unwrap()).unwrap();
        assert_eq!(got.items().len(), 4);
        // Let go, nothing of them stays.
        let s = Arc::make_mut(&mut wb.sheets[0]);
        [7, 8, 9].into_iter().for_each(|id| sheet_drop(s, id));
        assert!(s.shapes.is_empty() && s.preserved.as_ref().map_or(0, |p| p.parts.len() + p.package_rels.len() + p.elements.len()) == bare.map_or(0, |p| p.parts.len() + p.package_rels.len() + p.elements.len()));
    }

    #[test]
    fn a_document_takes_pieces_in_and_keeps_them() {
        let theme = Theme::default();
        let mut doc = Document::new();
        let icon = icons::named("heart").unwrap().piece(Default::default(), &Default::default(), &theme, &frame(Home::Page, 2)).unwrap();
        let of = [page(&mut doc, drawn().piece(&frame(Home::Page, 1), &theme).unwrap(), "A diagram").unwrap(), page(&mut doc, icon, "A heart").unwrap()];
        for object in of {
            let start = doc.start_of(wordcraft_doc::StoryRef::Body);
            doc.insert_object(&start, object, &Default::default()).unwrap();
        }
        let bytes = wordcraft_docx::write(&doc).unwrap();
        let files = read(&bytes);
        let part = "word/document.xml";
        let xml = String::from_utf8_lossy(&files[part]).into_owned();
        let got = Diagram::read(Source::of(&xml, &|id| related(&files, part, id)).unwrap()).unwrap();
        assert_eq!((got.items()[0].text.as_str(), got.is_changed()), ("First", false));
        // Opened by the engine, a diagram is an object with its parts still.
        let back = wordcraft_docx::read(&bytes).unwrap();
        let mut found = None;
        back.objects_in_reading_order_at(&mut |p, n| {
            if let InlineObject::Graphic { graphic, .. } = &p.objects[n] {
                found = found.take().or(graphic.source.clone());
            }
            true
        });
        let source = found.expect("a diagram");
        let got = Diagram::read(Source::of(&source.xml, &|id| page_part(&back, &source, id)).unwrap()).unwrap();
        assert_eq!(got.items().len(), 3);
    }

    #[test]
    fn a_shape_of_a_deck_holds_a_piece_and_gives_it_back() {
        let theme = Theme::default();
        let mut held: Vec<(String, Arc<Vec<u8>>)> = Vec::new();
        let mut put = |piece: &Piece| {
            slide(piece, &mut |name, _, bytes| {
                held.push((name.into(), Arc::new(bytes)));
                held.len() as u32 - 1
            })
        };
        let mut d = Diagram::new(Layout::of("pList1").or(Layout::of("bList2")).unwrap());
        d.set_text(0, "First");
        let png = super::super::draw::png(2, 2, vec![200; 16]).unwrap();
        d.set_picture(0, Some(super::super::diagram::Picture { bytes: Arc::new(png), ext: "png" }));
        let diagram = put(&d.piece(&frame(Home::Slide, 4), &theme).unwrap());
        let equation = put(&Equation::linear("a/b").piece(&frame(Home::Slide, 5), &theme).unwrap());
        let model = put(&model3d::tests::cube().piece(&frame(Home::Slide, 6)).unwrap());
        assert!(!format!("{diagram}{equation}{model}").contains("rIdPart"));
        let media = |n: u32| held.get(n as usize).cloned();
        let got = Diagram::read(Source::of(&diagram, &|id| slide_part(id, &media)).unwrap()).unwrap();
        assert_eq!((got.items()[0].text.as_str(), got.is_changed()), ("First", false));
        assert!(got.items()[0].picture.is_some());
        // And again, as it is changed.
        assert!(!got.piece(&frame(Home::Slide, 4), &theme).unwrap().xml.is_empty());
        assert_eq!(super::super::equation::in_shape(&equation).len(), 1);
        assert!(model3d::Model::read(&model, &|id| slide_bytes(id, &media)).is_some());
        for part in [&diagram, &equation, &model] {
            assert!(super::super::xml::parse(part.as_bytes()).is_some());
        }
    }
}
