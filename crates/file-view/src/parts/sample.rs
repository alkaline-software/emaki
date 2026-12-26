//! The least package of each kind of document with pieces in it. A diagram
//! is drawn from one (`draw.rs`), the tests read their work back out of
//! them, and the example writes them for Office to open.

use std::io::Write as _;

use super::{emu, xml::escape, Home, Piece, Theme, NS_A, REL};

const NS_P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const NS_XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const NS_S: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const NS_W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

#[derive(Default)]
struct Package {
    files: Vec<(String, Vec<u8>)>,
    kinds: Vec<(String, String)>,
    /// What stands for each piece where a reader knows none like it, as `pieces` made them.
    still: Vec<Option<String>>,
}

impl Package {
    fn part(&mut self, name: &str, kind: &str, body: String) {
        self.kinds.push((format!("/{name}"), kind.into()));
        self.files.push((name.into(), format!("{HEAD}{body}").into_bytes()));
    }

    fn rels(&mut self, of: &str, all: &[(String, String, String)]) {
        let (dir, name) = of.rsplit_once('/').unwrap_or(("", of));
        let one = |(id, kind, to): &(String, String, String)| format!("<Relationship Id=\"{id}\" Type=\"{kind}\" Target=\"{to}\"/>");
        let at = if dir.is_empty() { format!("_rels/{name}.rels") } else { format!("{dir}/_rels/{name}.rels") };
        self.files.push((at, format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{}</Relationships>", all.iter().map(one).collect::<String>()).into_bytes()));
    }

    /// The pieces' parts put under `root`, and their XML with the ids they
    /// have there; the relationships go after those in `rels`.
    fn pieces(&mut self, root: &str, pieces: &[Piece], rels: &mut Vec<(String, String, String)>) -> Vec<String> {
        let mut out = Vec::new();
        for piece in pieces {
            let mut names = Vec::new();
            let tied = piece.clone().tied(|part| {
                let n = self.files.len() + names.len() + 1;
                let id = format!("rId{}", rels.len() + 1);
                names.push(format!("{root}/{}/{}{n}.{}", part.folder, part.stem, part.ext));
                rels.push((id.clone(), part.rel.into(), format!("../{}/{}{n}.{}", part.folder, part.stem, part.ext)));
                id
            });
            for (part, name) in tied.parts.iter().zip(names) {
                let own: Vec<_> = part
                    .own
                    .iter()
                    .map(|p| {
                        let n = self.files.len() + 1000;
                        let of = format!("{root}/{}/{}{n}.{}", p.folder, p.stem, p.ext);
                        self.kinds.push((format!("/{of}"), p.kind.into()));
                        self.files.push((of, p.bytes.to_vec()));
                        (p.id.clone(), p.rel.to_string(), format!("../{}/{}{n}.{}", p.folder, p.stem, p.ext))
                    })
                    .collect();
                if !own.is_empty() {
                    self.rels(&name, &own);
                }
                self.kinds.push((format!("/{name}"), part.kind.into()));
                self.files.push((name, part.bytes.to_vec()));
            }
            self.still.push(tied.fallback);
            out.push(tied.xml);
        }
        out
    }

    fn done(mut self) -> Vec<u8> {
        let kinds: String = self.kinds.iter().map(|(name, kind)| format!("<Override PartName=\"{name}\" ContentType=\"{kind}\"/>")).collect();
        let types = format!("{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>{kinds}</Types>");
        self.files.insert(0, ("[Content_Types].xml".into(), types.into_bytes()));
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let how = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in self.files {
            // A vector takes what it is given.
            let _ = zip.start_file(name, how).map(|()| zip.write_all(&bytes));
        }
        zip.finish().map(|c| c.into_inner()).unwrap_or_default()
    }
}

fn rel(n: usize, kind: &str, to: &str) -> (String, String, String) {
    (format!("rId{n}"), if kind.starts_with("http") { kind.into() } else { format!("{REL}/{kind}") }, to.into())
}

pub(crate) fn theme_xml(theme: &Theme) -> String {
    let colors: String = super::SLOTS.iter().zip(theme.colors).map(|(n, c)| format!("<a:{n}><a:srgbClr val=\"{c:06X}\"/></a:{n}>")).collect();
    let face = |n: &str, face: &str| format!("<a:{n}><a:latin typeface=\"{}\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/></a:{n}>", escape(face));
    let ph = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>";
    let steps = |a: (u32, u32), b: (u32, u32)| {
        let stop = |at: u32, (lum, sat): (u32, u32)| format!("<a:gs pos=\"{at}\"><a:schemeClr val=\"phClr\"><a:satMod val=\"{sat}\"/><a:lumMod val=\"{lum}\"/></a:schemeClr></a:gs>");
        format!("<a:gradFill rotWithShape=\"1\"><a:gsLst>{}{}</a:gsLst><a:lin ang=\"5400000\" scaled=\"0\"/></a:gradFill>", stop(0, a), stop(100_000, b))
    };
    let line = |w: u32| format!("<a:ln w=\"{w}\" cap=\"flat\" cmpd=\"sng\" algn=\"ctr\">{ph}<a:prstDash val=\"solid\"/><a:miter lim=\"800000\"/></a:ln>");
    let shade = "<a:effectStyle><a:effectLst><a:outerShdw blurRad=\"57150\" dist=\"19050\" dir=\"5400000\" algn=\"ctr\" rotWithShape=\"0\"><a:srgbClr val=\"000000\"><a:alpha val=\"63000\"/></a:srgbClr></a:outerShdw></a:effectLst></a:effectStyle>";
    let none = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    format!(
        "<a:theme xmlns:a=\"{NS_A}\" name=\"Office Theme\"><a:themeElements><a:clrScheme name=\"Office\">{colors}</a:clrScheme><a:fontScheme name=\"Office\">{}{}</a:fontScheme><a:fmtScheme name=\"Office\"><a:fillStyleLst>{ph}{}{}</a:fillStyleLst><a:lnStyleLst>{}{}{}</a:lnStyleLst><a:effectStyleLst>{none}{none}{shade}</a:effectStyleLst><a:bgFillStyleLst>{ph}{ph}{ph}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>",
        face("majorFont", &theme.heads),
        face("minorFont", &theme.words),
        steps((110_000, 105_000), (105_000, 103_000)),
        steps((102_000, 103_000), (78_000, 120_000)),
        line(12700),
        line(19050),
        line(25400),
    )
}

/// A deck with a slide for each list of pieces, each slide this large.
pub fn deck(theme: &Theme, size: (f32, f32), slides: &[Vec<Piece>]) -> Vec<u8> {
    const CT: &str = "application/vnd.openxmlformats-officedocument.presentationml";
    let root = format!("xmlns:a=\"{NS_A}\" xmlns:r=\"{REL}\" xmlns:p=\"{NS_P}\"");
    let tree = |inner: &str| format!("<p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>{inner}</p:spTree></p:cSld>");
    let keep = "<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>";
    let mut p = Package::default();
    p.rels("", &[rel(1, "officeDocument", "ppt/presentation.xml")]);
    let ids: String = (0..slides.len()).map(|n| format!("<p:sldId id=\"{}\" r:id=\"rId{}\"/>", 256 + n, n + 2)).collect();
    p.part("ppt/presentation.xml", &format!("{CT}.presentation.main+xml"), format!("<p:presentation {root}><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx=\"{}\" cy=\"{}\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/></p:presentation>", emu(size.0), emu(size.1)));
    let mut all = vec![rel(1, "slideMaster", "slideMasters/slideMaster1.xml")];
    all.extend((0..slides.len()).map(|n| rel(n + 2, "slide", &format!("slides/slide{}.xml", n + 1))));
    all.push(rel(slides.len() + 2, "theme", "theme/theme1.xml"));
    p.rels("ppt/presentation.xml", &all);
    p.part("ppt/theme/theme1.xml", "application/vnd.openxmlformats-officedocument.theme+xml", theme_xml(theme));
    let styles = |face: &str, size: u32| format!("<a:lvl1pPr algn=\"l\"><a:defRPr sz=\"{size}\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+{face}-lt\"/><a:ea typeface=\"+{face}-ea\"/><a:cs typeface=\"+{face}-cs\"/></a:defRPr></a:lvl1pPr>");
    p.part("ppt/slideMasters/slideMaster1.xml", &format!("{CT}.slideMaster+xml"), format!("<p:sldMaster {root}>{}<p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/><p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle>{}</p:titleStyle><p:bodyStyle>{}</p:bodyStyle><p:otherStyle>{}</p:otherStyle></p:txStyles></p:sldMaster>", tree(""), styles("mj", 4400), styles("mn", 2800), styles("mn", 1800)));
    p.rels("ppt/slideMasters/slideMaster1.xml", &[rel(1, "slideLayout", "../slideLayouts/slideLayout1.xml"), rel(2, "theme", "../theme/theme1.xml")]);
    p.part("ppt/slideLayouts/slideLayout1.xml", &format!("{CT}.slideLayout+xml"), format!("<p:sldLayout {root} type=\"blank\" preserve=\"1\">{}{keep}</p:sldLayout>", tree("")));
    p.rels("ppt/slideLayouts/slideLayout1.xml", &[rel(1, "slideMaster", "../slideMasters/slideMaster1.xml")]);
    for (n, pieces) in slides.iter().enumerate() {
        let mut rels = vec![rel(1, "slideLayout", "../slideLayouts/slideLayout1.xml")];
        let inner = p.pieces("ppt", pieces, &mut rels).concat();
        let name = format!("ppt/slides/slide{}.xml", n + 1);
        p.part(&name, &format!("{CT}.slide+xml"), format!("<p:sld {root}>{}{keep}</p:sld>", tree(&inner)));
        p.rels(&name, &rels);
    }
    p.done()
}

/// A workbook of one sheet, each piece at its place over it.
pub fn sheet(theme: &Theme, pieces: &[Piece], at: &[(f32, f32)]) -> Vec<u8> {
    const CT: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let mut p = Package::default();
    p.rels("", &[rel(1, "officeDocument", "xl/workbook.xml")]);
    p.part("xl/workbook.xml", &format!("{CT}.sheet.main+xml"), format!("<workbook xmlns=\"{NS_S}\" xmlns:r=\"{REL}\"><sheets><sheet name=\"Sheet1\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>"));
    p.rels("xl/workbook.xml", &[rel(1, "worksheet", "worksheets/sheet1.xml"), rel(2, "theme", "theme/theme1.xml")]);
    p.part("xl/theme/theme1.xml", "application/vnd.openxmlformats-officedocument.theme+xml", theme_xml(theme));
    p.part("xl/worksheets/sheet1.xml", &format!("{CT}.worksheet+xml"), format!("<worksheet xmlns=\"{NS_S}\" xmlns:r=\"{REL}\"><sheetData/><drawing r:id=\"rId1\"/></worksheet>"));
    p.rels("xl/worksheets/sheet1.xml", &[rel(1, "drawing", "../drawings/drawing1.xml")]);
    let mut rels = Vec::new();
    let inner: String = p
        .pieces("xl", pieces, &mut rels)
        .iter()
        .zip(pieces.iter().zip(at))
        .map(|(xml, (piece, at))| format!("<xdr:absoluteAnchor><xdr:pos x=\"{}\" y=\"{}\"/><xdr:ext cx=\"{}\" cy=\"{}\"/>{xml}<xdr:clientData/></xdr:absoluteAnchor>", emu(at.0), emu(at.1), emu(piece.size.0), emu(piece.size.1)))
        .collect();
    p.part("xl/drawings/drawing1.xml", "application/vnd.openxmlformats-officedocument.drawing+xml", format!("<xdr:wsDr xmlns:xdr=\"{NS_XDR}\" xmlns:a=\"{NS_A}\" xmlns:r=\"{REL}\">{inner}</xdr:wsDr>"));
    p.rels("xl/drawings/drawing1.xml", &rels);
    p.done()
}

/// A document with a paragraph for each piece, which stands in its line.
/// The alternative text is in the line's own `wp:docPr`.
pub fn page(theme: &Theme, pieces: &[(Piece, String)]) -> Vec<u8> {
    const CT: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    let mut p = Package::default();
    p.rels("", &[rel(1, "officeDocument", "word/document.xml")]);
    let mut rels = vec![rel(1, "theme", "theme/theme1.xml")];
    let bare: Vec<Piece> = pieces.iter().map(|(p, _)| p.clone()).collect();
    let made = p.pieces("word", &bare, &mut rels);
    let still: Vec<Option<String>> = std::mem::take(&mut p.still);
    for r in &mut rels {
        r.2 = r.2.trim_start_matches("../").into();
    }
    let lines: String = made
        .iter()
        .zip(pieces)
        .enumerate()
        .map(|(n, (xml, (piece, alt)))| {
            let line = |xml: &str| format!("<w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{}\" cy=\"{}\"/><wp:docPr id=\"{}\" name=\"Graphic {}\" descr=\"{}\"/><wp:cNvGraphicFramePr/>{xml}</wp:inline></w:drawing>", emu(piece.size.0), emu(piece.size.1), n + 1, n + 1, escape(alt));
            // A thing is known by the name of its own kind, which the page declares.
            match &still[n] {
                Some(other) => format!("<w:p><w:r><mc:AlternateContent><mc:Choice Requires=\"am3d\">{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent></w:r></w:p>", line(xml), line(other)),
                None => format!("<w:p><w:r>{}</w:r></w:p>", line(xml)),
            }
        })
        .collect();
    p.part("word/document.xml", &format!("{CT}.document.main+xml"), format!("<w:document xmlns:w=\"{NS_W}\" xmlns:r=\"{REL}\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" xmlns:am3d=\"http://schemas.microsoft.com/office/drawing/2017/model3d\"><w:body>{lines}<w:sectPr><w:pgSz w:w=\"12240\" w:h=\"15840\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"720\" w:footer=\"720\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>"));
    p.rels("word/document.xml", &rels);
    p.part("word/theme/theme1.xml", "application/vnd.openxmlformats-officedocument.theme+xml", theme_xml(theme));
    p.done()
}

/// A document whose part of the text is this one, whole.
pub(crate) fn document(body: &str) -> Vec<u8> {
    let mut p = Package::default();
    p.rels("", &[rel(1, "officeDocument", "word/document.xml")]);
    p.part("word/document.xml", "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml", body.into());
    p.done()
}

/// A part another names by a relationship, and those it names itself, from
/// a package read (`read`): what a host's own package gives a reader here.
pub fn related(files: &std::collections::BTreeMap<String, Vec<u8>>, of: &str, id: &str) -> Option<super::Part> {
    let (dir, name) = of.rsplit_once('/')?;
    let rels = super::xml::parse(files.get(&format!("{dir}/_rels/{name}.rels"))?)?;
    let one = |r: &super::xml::El| {
        let (to, kind) = (r.attr("Target")?, r.attr("Type")?);
        let mut at: Vec<&str> = if to.starts_with('/') { Vec::new() } else { dir.split('/').collect() };
        for step in to.trim_start_matches('/').split('/') {
            match step {
                ".." => drop(at.pop()),
                s => at.push(s),
            }
        }
        let path = at.join("/");
        let own = files.get(&format!("{}/_rels/{}.rels", path.rsplit_once('/')?.0, path.rsplit_once('/')?.1)).and_then(|r| super::xml::parse(r)).map(|r| r.root.els().filter_map(|e| Some(e.attr("Id")?.to_string())).collect::<Vec<_>>()).unwrap_or_default();
        super::diagram::part_of(r.attr("Id")?, kind, path.rsplit_once('.')?.1, files.get(&path)?.clone(), own.iter().filter_map(|id| related(files, &path, id)).collect())
    };
    let found = rels.root.els().find(|r| r.attr("Id") == Some(id))?;
    one(found)
}

/// The parts of a package by name, for a test that reads its work back.
pub fn read(bytes: &[u8]) -> std::collections::BTreeMap<String, Vec<u8>> {
    use std::io::Read as _;
    let mut out = std::collections::BTreeMap::new();
    let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else { return out };
    for i in 0..zip.len() {
        let Ok(mut f) = zip.by_index(i) else { continue };
        let mut body = Vec::new();
        if f.read_to_end(&mut body).is_ok() {
            out.insert(f.name().to_string(), body);
        }
    }
    out
}

/// A piece for each kind of document, for a sample of all three.
pub fn homes() -> [Home; 3] {
    [Home::Slide, Home::Sheet, Home::Page]
}
